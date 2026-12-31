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

//! The card "Run": puts the plugin on the card and starts the game in the emulator. With the address of the FTP server of a
//! console, it sends the plugin and the files of the studio to the console instead.
//!
//! By default it downloads the plugin that GitHub built for the newest release. A coder can build it from its sources instead:
//! the build is the one of the plugin, in the shell of devkitPro (the shell of the system on Linux): `make -j8 run-overlay GAME=...`,
//! with the game of the dump that is open in the studio. The studio gives to make the SD card folder, so the user writes no file
//! `config.mk`. It gives `EMULATOR=true`, checks that the plugin file is new on the card, then starts the emulator itself.

use crate::setup::Step;
use crate::{ftp, update, Field, State};
use gen6_core::game::Game;
use gen6_core::setting;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::collections::HashMap;
use std::time::{Duration, SystemTime};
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
/// The sources of the plugin.
pub(crate) const PLUGIN_REPOSITORY: &str = "https://github.com/David-Darras/gen6-studio-plugin.git";
/// The name of the plugin file on the card, the same as in the Makefile.
const PLUGIN_FILE: &str = "gen6_studio_plugin.3gx";
/// The published plugin of the newest release, without the name of the game.
const RELEASED_PLUGIN: &str = "https://github.com/David-Darras/gen6-studio-plugin/releases/latest/download/gen6_studio_plugin_";
/// The width of the label of a row.
const LABEL_WIDTH: f32 = 120.0;
/// The width of the card of the build.
const CARD_WIDTH: f32 = 680.0;
/// The room that the output needs to be next to the card of the build.
const OUTPUT_MIN_WIDTH: f32 = 320.0;
/// The height of the lines of the output when its card is under the card of the build.
const OUTPUT_HEIGHT: f32 = 280.0;
/// The height of the card of the output around its lines: its margins and its title.
const OUTPUT_AROUND: f32 = 40.0;
/// The number of lines of the output that stay.
const KEPT_LINES: usize = 600;

/// Where devkitPro usually is.
fn usual_devkitpro() -> String {
    if cfg!(windows) {
        "C:/devkitPro".to_string()
    } else {
        std::env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".to_string())
    }
}

/// The shell that runs make.
pub(crate) fn shell_of(devkitpro: &Path) -> PathBuf {
    if cfg!(windows) {
        devkitpro.join("msys2/usr/bin/bash.exe")
    } else {
        PathBuf::from("/bin/bash")
    }
}

/// The lines `NAME := value` of a file `config.mk` that the user wrote before the studio did this: they fill the empty fields.
fn parse_config(text: &str) -> HashMap<String, String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.starts_with('#'));
    lines
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.trim_end_matches([':', '?']).trim().to_string(), value.trim().trim_matches('"').to_string()))
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

/// The folder `sdmc` (or the root of the card) from the folder of the studio for a game.
fn card_of(studio_root: &Path) -> Result<PathBuf, String> {
    let card = studio_root.parent().filter(|folder| folder.file_name().is_some_and(|name| name == "gen6-studio")).and_then(Path::parent);
    let card = card.ok_or("The SD card folder is not the one of a console: give the folder sdmc of Azahar in the first card.")?;
    if card.join("Nintendo 3DS").is_dir() {
        Ok(card.to_path_buf())
    } else {
        Err(format!("{} has no folder \"Nintendo 3DS\": it is not the SD card of the emulator. Give the folder sdmc of Azahar (menu File, \"Open Azahar Folder\").", card.display()))
    }
}

/// The file of the options of Azahar.
fn azahar_options() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|folder| Path::new(&folder).join("Azahar/config/qt-config.ini"))
    } else {
        std::env::var_os("HOME").map(|folder| Path::new(&folder).join(".config/azahar-emu/qt-config.ini"))
    }
}

/// true when the options of Azahar switch the plugins off.
fn loader_is_off(options: &str) -> bool {
    options.lines().any(|line| line.trim() == "plugin_loader=false")
}

/// Where the plugin of a run comes from.
enum Source {
    /// The sources, built with devkitPro.
    Build {
        shell: PathBuf,
        plugin: PathBuf,
        devkitpro: PathBuf,
        /// Words after the command of make (the tests give another folder for the plugin file).
        more: String,
    },
    /// A published file, at this address.
    Download(String),
}

/// What one run does.
struct Job {
    source: Source,
    /// The game of the plugin.
    target: Game,
    /// The SD card of the emulator.
    sdmc: PathBuf,
    /// The plugin file that the run must write.
    installed: PathBuf,
    emulator: String,
    game: String,
    /// The console that gets the files by FTP. None: the emulator starts.
    console: Option<Console>,
}

/// What a send to a console needs.
struct Console {
    address: String,
    /// The folder of the studio for the game, and the romfs of the mod.
    studio: PathBuf,
    romfs: PathBuf,
    /// The list of what this console got.
    sent: PathBuf,
    /// Every file goes again.
    all: bool,
}

/// The plugin file and the files of the studio go to the console.
fn send(shared: &Shared, job: &Job, console: &Console, repaint: &dyn Fn()) -> Result<(), String> {
    let title_id = job.target.title_id();
    let files = ftp::files_of(&console.studio, &console.romfs, title_id);
    let plugin = format!("luma/plugins/{title_id}/{PLUGIN_FILE}");
    let say = |line: String| {
        lock(shared).lines.push(line);
        repaint();
    };
    ftp::send(&console.address, (&job.installed, &plugin), &files, &console.sent, console.all, &say)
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

/// Puts the plugin of the job on the card.
fn install(shared: &Shared, job: &Job, repaint: &dyn Fn()) -> Result<(), String> {
    match &job.source {
        Source::Build { shell, plugin, devkitpro, more } => build(shared, job, (shell, plugin, devkitpro, more), repaint),
        Source::Download(address) => {
            update::check_up_to_date()?;
            lock(shared).lines.push(format!("Downloading {address}"));
            repaint();
            update::download(address, &job.installed, b"3GX$")?;
            lock(shared).lines.push(format!("Installed: {}", job.installed.display()));
            Ok(())
        }
    }
}

/// Runs make; each line of its output goes to the progress.
fn build(shared: &Shared, job: &Job, (shell, plugin, devkitpro, more): (&Path, &Path, &Path, &str), repaint: &dyn Fn()) -> Result<(), String> {
    let quoted = |path: &Path| path.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
    // The login shell of devkitPro sets these variables. The shell of Linux does not always have them.
    let setup = if cfg!(windows) {
        String::new()
    } else {
        format!("export DEVKITPRO='{0}' DEVKITARM='{0}/devkitARM' PATH='{0}/tools/bin':\"$PATH\"; ", quoted(devkitpro))
    };
    let script = format!("exec 2>&1; {setup}cd '{}' && {} SDMC='{}' EMULATOR=true{}", quoted(plugin), make_command(job.target), quoted(&job.sdmc), more);
    let started = SystemTime::now();
    let mut make = quiet(shell)
        .args(["-lc", &script])
        .env("MSYSTEM", "MSYS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", shell.display()))?;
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
    if !status.success() {
        return Err("The build failed: the output says why.".to_string());
    }
    // The game must not start with an old plugin. A card keeps the time with a step of two seconds.
    let written = std::fs::metadata(&job.installed).and_then(|file| file.modified());
    if written.is_ok_and(|time| time + Duration::from_secs(2) >= started) {
        Ok(())
    } else {
        Err(format!("The build did not write a new plugin file: {}", job.installed.display()))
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
        let result = install(&shared, &job, &repaint).and_then(|()| match &job.console {
            Some(console) => send(&shared, &job, console, &repaint),
            None => play(&shared, &job),
        });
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
    emulator: Field,
    rom: Field,
    /// The address of the FTP server of the console.
    ftp: Field,
    /// The next send has every file.
    send_all: bool,
    /// true: build the plugin from its sources.
    build: bool,
    /// Whether git is there, once asked.
    git: Option<bool>,
    /// The game whose values the fields took.
    filled: Option<Option<Game>>,
    shared: Shared,
}

/// Why a folder cannot be the one of the plugin.
fn check_plugin(folder: &Path) -> Result<(), String> {
    if folder.join("Makefile").is_file() && folder.join("overlay").is_dir() {
        Ok(())
    } else {
        Err("This folder is not the Gen6 plugin. Press \"Download the plugin\".".into())
    }
}

/// Why a folder cannot be the one of devkitPro: the first tool that is not there.
fn check_devkitpro(folder: &Path) -> Result<(), String> {
    let exe = std::env::consts::EXE_SUFFIX;
    if !shell_of(folder).is_file() {
        return Err("This folder is not devkitPro. Install it (the folder is usually C:/devkitPro).".into());
    }
    if !folder.join(format!("devkitARM/bin/arm-none-eabi-g++{exe}")).is_file() || !folder.join("libctru").is_dir() {
        return Err("devkitPro has no 3DS tools: install the group \"3ds-dev\".".into());
    }
    let mut places = vec![folder.join("tools/bin"), folder.join("msys2/usr/bin")];
    if !cfg!(windows) {
        places.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    }
    if !places.iter().any(|place| place.join(format!("3gxtool{exe}")).is_file()) {
        return Err("3gxtool is not installed: see step 3 and 4 of the guide of the plugin, \"Install the tools\".".into());
    }
    Ok(())
}

/// Why a file cannot be the emulator.
fn check_emulator(file: &Path) -> Result<(), String> {
    let name = file.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let program = !cfg!(windows) || name.ends_with(".exe");
    if file.is_file() && program && name.contains("azahar") {
        Ok(())
    } else {
        Err("This is not the program of Azahar (azahar.exe, or the Azahar AppImage on Linux).".into())
    }
}

/// Why a file cannot be the game.
fn check_rom(file: &Path) -> Result<(), String> {
    let extension = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if file.is_file() && ["3ds", "cci", "cxi", "cia"].contains(&extension.as_str()) {
        Ok(())
    } else {
        Err("This is not a game file (.3ds, .cci, .cxi or .cia).".into())
    }
}

/// What one row of the card asks for.
struct Row {
    title: &'static str,
    hint: &'static str,
    picker: &'static str,
    /// true: a file. false: a folder.
    file: bool,
    check: fn(&Path) -> Result<(), String>,
    keep: fn(&mut setting::Settings, String),
}

/// Draws one row of the card on one line, and checks it. A path that the user gives is kept for the next run.
fn checked_row(ui: &mut egui::Ui, row: Row, field: &mut Field) -> Option<PathBuf> {
    let clean = |text: &str| text.trim().trim_matches('"').to_string();
    let given = clean(&field.text);
    let path = (!given.is_empty()).then(|| PathBuf::from(&given));
    let error = path.as_deref().and_then(|path| (row.check)(path).err());
    let state = match (&error, &path) {
        (Some(message), _) => State::Refused(message),
        (None, Some(_)) => State::Found,
        (None, None) => State::Empty,
    };
    let mut apply = false;
    ui.push_id(row.title, |ui| {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(LABEL_WIDTH, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label(row.title);
            });
            let edit = ui.add(egui::TextEdit::singleline(&mut field.text).desired_width(ui.available_width() - 180.0).hint_text(row.hint));
            apply = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if widget::button(ui, "Browse...") {
                let dialog = gen6_ui::dialog::FileDialog::new().set_title(row.picker);
                if let Some(chosen) = if row.file { dialog.pick_file() } else { dialog.pick_folder() } {
                    field.text = chosen.to_string_lossy().to_string();
                    apply = true;
                }
            }
            match state {
                State::Refused(_) => widget::badge(ui, "Not usable", color::ROSE),
                State::Found => widget::badge(ui, "Ready", color::GREEN),
                State::Empty => widget::badge(ui, "Missing", color::amber()),
            }
        });
        if let State::Refused(message) = state {
            ui.label(widget::hint(message));
        }
    });
    if apply {
        let given = clean(&field.text);
        if (row.check)(Path::new(&given)).is_ok() {
            let mut settings = setting::read();
            (row.keep)(&mut settings, given);
            setting::write(&settings);
        }
    }
    path.filter(|_| error.is_none())
}

/// Where the plugin is downloaded: next to the sources of the studio.
fn plugin_folder() -> Option<PathBuf> {
    update::studio_folder().as_deref().and_then(Path::parent).map(|folder| folder.join("gen6-studio-plugin"))
}

/// The folder of this computer where the plugin of a console waits, with the lists of what the consoles got.
fn staging_folder() -> Option<PathBuf> {
    setting::own_folder().map(|folder| folder.join("console"))
}

/// Starts the download of the plugin next to the sources of the studio.
fn download(shared: &Shared, folder: PathBuf, repaint: impl Fn() + Send + 'static) {
    {
        let mut progress = lock(shared);
        progress.phase = Phase::Building;
        progress.lines = vec![format!("Downloading the plugin to {}...", folder.display())];
    }
    let shared = shared.clone();
    std::thread::spawn(move || {
        let result = update::git(folder.parent().unwrap_or(&folder), &["clone", PLUGIN_REPOSITORY, &folder.to_string_lossy()]);
        let mut progress = lock(&shared);
        progress.phase = match result {
            Ok(_) => Phase::Idle,
            Err(message) => Phase::Failed(message),
        };
        if progress.phase == Phase::Idle {
            progress.lines.push("The plugin is downloaded.".to_string());
        }
        drop(progress);
        repaint();
    });
}

impl Run {
    /// The first values: the settings, then an old file `config.mk`, then the usual places.
    fn fill(&mut self, open: Option<Game>) {
        let settings = setting::read();
        self.build = settings.build_plugin;
        let next_to_studio = plugin_folder();
        let plugin = settings.plugin.filter(|folder| check_plugin(Path::new(folder)).is_ok());
        let plugin = plugin.or_else(|| next_to_studio.filter(|folder| check_plugin(folder).is_ok()).map(|folder| folder.to_string_lossy().to_string()));
        self.plugin.text = plugin.unwrap_or_default();
        let config = std::fs::read_to_string(Path::new(&self.plugin.text).join("config.mk")).map(|text| parse_config(&text)).unwrap_or_default();
        self.ftp.text = settings.console_ftp.unwrap_or_default();
        let usual = usual_devkitpro();
        let usual = shell_of(Path::new(&usual)).is_file().then_some(usual);
        self.devkitpro.text = settings.devkitpro.or(usual).unwrap_or_default();
        let usual = if cfg!(windows) { "C:/Program Files/Azahar/azahar.exe" } else { "/usr/bin/azahar" };
        let usual = Path::new(usual).is_file().then(|| usual.to_string());
        self.emulator.text = settings.emulator.or_else(|| config.get("EMULATOR").cloned()).or(usual).unwrap_or_default();
        let from_config = open.and_then(|game| config.get("GAME_PATH").or_else(|| config.get(names_of(game).1)).cloned());
        let from_dump = settings.dump.filter(|dump| check_rom(Path::new(dump)).is_ok());
        self.rom.text = settings.rom.or(from_config).or(from_dump).unwrap_or_default();
    }

    /// The address of the console, when the user gave one that is right.
    pub(crate) fn console(&self) -> Option<String> {
        ftp::address(&self.ftp.text).ok()
    }

    /// Fills the fields now, not at the next frame.
    pub(crate) fn fill_now(&mut self, open: Option<Game>) {
        self.filled = Some(open);
        self.fill(open);
    }

    /// Reads the settings again at the next frame.
    pub(crate) fn refill(&mut self) {
        self.filled = None;
    }

    /// What the setup can do without the user: the folder to download the plugin to, and the devkitPro that lacks a tool.
    pub(crate) fn automatic(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        if !self.build {
            return (None, None);
        }
        let plugin = check_plugin(Path::new(self.plugin.text.trim())).is_err().then(plugin_folder).flatten().filter(|folder| !folder.exists());
        let devkitpro = PathBuf::from(self.devkitpro.text.trim());
        let lacks = cfg!(windows) && shell_of(&devkitpro).is_file() && check_devkitpro(&devkitpro).is_err();
        (plugin, lacks.then_some(devkitpro))
    }

    /// The steps of the setup, as they are now.
    pub(crate) fn steps(&self, dump: bool, studio_root: Option<&Path>) -> Vec<Step> {
        let step = |title, check: Result<(), String>, how: &str, link| {
            let how = check.as_ref().err().map(|why| format!("{why} {how}")).unwrap_or_default();
            Step { title, done: check.is_ok(), how, link }
        };
        let need = |ok: bool| if ok { Ok(()) } else { Err(String::new()) };
        let path = |field: &Field| PathBuf::from(field.text.trim().trim_matches('"'));
        let mut steps = vec![
            step("Romfs dump of the game", need(dump), "Dump it (see the guide), then give it in the first field.", None),
            step("SD card of the emulator", studio_root.map_or(Err(String::new()), |root| card_of(root).map(|_| ())), "Give the folder sdmc of Azahar in the first card.", None),
            step("Plugin", check_plugin(&path(&self.plugin)), "Press Set up everything again.", None),
            step("devkitPro", check_devkitpro(&path(&self.devkitpro)), "Install it with \"3DS Development\", keep its folder, then press Set up everything again.", Some(("Download devkitPro", "https://github.com/devkitPro/installer/releases"))),
            step("Azahar", check_emulator(&path(&self.emulator)), "Install it, then give its program in the card Run.", Some(("Download Azahar", "https://azahar-emu.org"))),
            step("Game file", check_rom(&path(&self.rom)), "Give your game in the card Run.", None),
        ];
        if self.console().is_some() {
            steps.retain(|step| !["SD card of the emulator", "Azahar", "Game file"].contains(&step.title));
        }
        if !self.build {
            steps.retain(|step| !["Plugin", "devkitPro"].contains(&step.title));
        }
        steps
    }

    /// `open` is the game of the dump that the studio has, if it has one.
    pub fn card(&mut self, ui: &mut egui::Ui, open: Option<Game>, studio_root: Option<&Path>) {
        if self.filled != Some(open) {
            self.filled = Some(open);
            self.fill(open);
        }
        // The output is next to the card of the build, or under it in a narrow window.
        if ui.available_width() >= CARD_WIDTH + OUTPUT_MIN_WIDTH {
            ui.horizontal_top(|ui| {
                let height = ui.vertical(|ui| self.build_card(ui, open, studio_root)).response.rect.height();
                // As high as the card of the build.
                ui.vertical(|ui| self.output(ui, height - OUTPUT_AROUND));
            });
        } else {
            self.build_card(ui, open, studio_root);
            ui.add_space(8.0);
            self.output(ui, OUTPUT_HEIGHT);
        }
    }

    /// The folders of the build and the button Run.
    fn build_card(&mut self, ui: &mut egui::Ui, open: Option<Game>, studio_root: Option<&Path>) {
        widget::card(ui, |ui| {
            ui.set_width(CARD_WIDTH.min(ui.available_width()));
            ui.label(widget::title("Run"));
            if widget::checkbox(ui, &mut self.build, "Build the plugin from its sources (for coders)").changed() {
                let mut settings = setting::read();
                settings.build_plugin = self.build;
                setting::write(&settings);
            }
            let mut tools = None;
            if self.build {
                let plugin = checked_row(ui, Row { title: "Plugin folder", hint: "C:\\...\\gen6-studio-plugin", picker: "Folder of the Gen6 plugin", file: false, check: check_plugin, keep: |s, path| s.plugin = Some(path) }, &mut self.plugin);
                if plugin.is_none() {
                    self.get_plugin(ui);
                }
                let devkitpro = checked_row(ui, Row { title: "devkitPro folder", hint: "C:/devkitPro", picker: "Folder of devkitPro", file: false, check: check_devkitpro, keep: |s, path| s.devkitpro = Some(path) }, &mut self.devkitpro);
                tools = plugin.zip(devkitpro);
            }
            self.ftp_row(ui);
            let console = self.console();
            if console.is_some() {
                ui.label(widget::hint("Run sends the files to this console. Start its FTP server first (ftpd), with the game closed."));
                widget::checkbox(ui, &mut self.send_all, "Send all the files again (another SD card, or a console that lost them)");
            }
            let mut emulator = None;
            let mut rom = None;
            let mut sdmc = None;
            if console.is_none() {
                emulator = checked_row(ui, Row { title: "Azahar program", hint: "azahar.exe", picker: "The program of Azahar", file: true, check: check_emulator, keep: |s, path| s.emulator = Some(path) }, &mut self.emulator);
                rom = checked_row(ui, Row { title: "Game file", hint: "game.3ds or game.cci", picker: "The game that Azahar starts", file: true, check: check_rom, keep: |s, path| s.rom = Some(path) }, &mut self.rom);
                sdmc = studio_root.map(card_of);
                if let Some(Err(why)) = &sdmc {
                    ui.label(egui::RichText::new(why).color(color::ROSE));
                }
                if sdmc.is_none() {
                    ui.label(egui::RichText::new("Give the SD card folder in the first card.").color(color::amber()));
                }
                if azahar_options().and_then(|file| std::fs::read_to_string(file).ok()).is_some_and(|options| loader_is_off(&options)) {
                    ui.label(egui::RichText::new("The plugin loader of Azahar is off: switch it on in Emulation, Configure, System.").color(color::amber()));
                }
            }
            ui.add_space(4.0);

            let (phase, game_runs) = {
                let mut progress = lock(&self.shared);
                let runs = progress.game.as_mut().is_some_and(|game| matches!(game.try_wait(), Ok(None)));
                (progress.phase.clone(), runs)
            };
            let building = phase == Phase::Building;
            let sdmc = sdmc.and_then(Result::ok);
            let source_ready = !self.build || tools.is_some();
            // For a console, the plugin goes first to a folder of this computer, then to the console.
            let ready = match &console {
                Some(address) => open.zip(studio_root).zip(staging_folder()).map(|((game, studio), staging)| {
                    let console = Console {
                        address: address.clone(),
                        studio: studio.to_path_buf(),
                        romfs: gen6_core::mods::romfs_folder(studio, game),
                        sent: staging.join(format!("sent_{}_{}.txt", address.replace(':', "_"), game.title_id())),
                        all: self.send_all,
                    };
                    (game, staging, String::new(), String::new(), Some(console))
                }),
                None => emulator.zip(rom).zip(open.zip(sdmc)).map(|((emulator, rom), (game, sdmc))| {
                    (game, sdmc, emulator.to_string_lossy().to_string(), rom.to_string_lossy().to_string(), None)
                }),
            };
            let ready = ready.filter(|_| source_ready);
            match open {
                Some(game) => ui.label(widget::hint(&format!("{}: the game of the dump.", game.name()))),
                None => ui.label(widget::hint("Open a romfs dump and give the SD card folder first.")),
            };
            ui.horizontal(|ui| {
                let clicked = ui
                    .add_enabled_ui(ready.is_some() && !building, |ui| {
                        let text = egui::RichText::new("▶ Run").color(color::WHITE).strong();
                        let (button, clicked) = widget::button_response(ui, text, Some(color::ACCENT));
                        button.on_hover_text(if console.is_some() {
                            "Sends the plugin and the files of the studio to the console by FTP."
                        } else {
                            "Puts the plugin on the SD card, then starts the emulator with the game. The emulator that this button started closes first."
                        });
                        clicked
                    })
                    .inner;
                match &phase {
                    Phase::Idle => {}
                    Phase::Building => {
                        ui.spinner();
                        ui.label("Working...");
                    }
                    Phase::Started if game_runs => widget::badge(ui, "Game running", color::GREEN),
                    Phase::Started if console.is_some() => widget::badge(ui, "Sent", color::GREEN),
                    Phase::Started => widget::badge(ui, "Built", color::GREEN),
                    Phase::Failed(_) => widget::badge(ui, "Failed", color::ROSE),
                }
                if let (true, Some((target, sdmc, emulator, game, console))) = (clicked, ready) {
                    self.send_all = false;
                    let installed = sdmc.join("luma/plugins").join(target.title_id()).join(PLUGIN_FILE);
                    let source = match tools {
                        Some((plugin, devkitpro)) => Source::Build { shell: shell_of(&devkitpro), plugin, devkitpro, more: String::new() },
                        None => Source::Download(format!("{RELEASED_PLUGIN}{}.3gx", names_of(target).0)),
                    };
                    let job = Job { source, target, sdmc, installed, emulator, game, console };
                    let ctx = ui.ctx().clone();
                    start(&self.shared, job, move || ctx.request_repaint());
                }
            });
            if let Phase::Failed(message) = &phase {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            }
        });
    }

    /// The address of the console. An empty field: Run uses the emulator.
    fn ftp_row(&mut self, ui: &mut egui::Ui) {
        let error = (!self.ftp.text.trim().is_empty()).then(|| ftp::address(&self.ftp.text).err()).flatten();
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(LABEL_WIDTH, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label("Console FTP");
            });
            let edit = ui.add(egui::TextEdit::singleline(&mut self.ftp.text).desired_width(ui.available_width() - 180.0).hint_text("192.168.1.94:5000, or empty for Azahar"));
            if edit.changed() {
                let mut settings = setting::read();
                settings.console_ftp = ftp::address(&self.ftp.text).ok();
                setting::write(&settings);
            }
            if self.console().is_some() {
                widget::badge(ui, "Ready", color::GREEN);
            }
        });
        if let Some(message) = error {
            ui.label(widget::hint(&message));
        }
    }

    /// The button that downloads the plugin, or the one that installs git first.
    fn get_plugin(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = plugin_folder() else { return };
        let git = *self.git.get_or_insert_with(update::has_git);
        ui.horizontal(|ui| {
            if !git {
                ui.label(egui::RichText::new("git is not installed.").color(color::ROSE));
                if cfg!(windows) && widget::button(ui, "Install git") {
                    // The installation is long: the window does not wait for it.
                    std::thread::spawn(update::install_git);
                }
                if !cfg!(windows) {
                    ui.label(widget::hint("Install it with the package manager (for example: sudo apt install git)."));
                }
                if widget::button(ui, "Check again") {
                    self.git = None;
                }
            } else if check_plugin(&folder).is_ok() {
                if widget::button(ui, "Use the downloaded plugin") {
                    self.plugin.text = folder.to_string_lossy().to_string();
                }
            } else if widget::button(ui, "Download the plugin") && lock(&self.shared).phase != Phase::Building {
                let ctx = ui.ctx().clone();
                self.plugin.text = folder.to_string_lossy().to_string();
                let mut settings = setting::read();
                settings.plugin = Some(self.plugin.text.clone());
                setting::write(&settings);
                download(&self.shared, folder.clone(), move || ctx.request_repaint());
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
    fn the_paths_of_an_old_config_file_are_read() {
        let config = parse_config("# EMULATOR := no\n\nEMULATOR := \"C:/Program Files/Azahar/azahar.exe\"\nXY_GAME_PATH := \"C:/cia/kujira.cci\"\n");
        assert_eq!(config["EMULATOR"], "C:/Program Files/Azahar/azahar.exe");
        assert_eq!(config[names_of(Game::X).1], "C:/cia/kujira.cci");
    }

    #[test]
    fn the_wrong_files_are_refused() {
        let folder = std::env::temp_dir().join(format!("gen6_checks_{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sdmc/gen6-studio/000400000011C500")).unwrap();
        let program = folder.join(format!("azahar{}", std::env::consts::EXE_SUFFIX));
        let (game, other) = (folder.join("game.cci"), folder.join("notes.txt"));
        for file in [&program, &game, &other] {
            std::fs::write(file, "x").unwrap();
        }
        assert!(check_emulator(&program).is_ok() && check_emulator(&other).is_err() && check_emulator(&game).is_err());
        assert!(check_rom(&game).is_ok() && check_rom(&other).is_err());
        assert!(check_devkitpro(&folder).is_err() && check_plugin(&folder).is_err());
        let studio = folder.join("sdmc/gen6-studio/000400000011C500");
        assert!(card_of(&studio).unwrap_err().contains("Nintendo 3DS"));
        std::fs::create_dir_all(folder.join("sdmc/Nintendo 3DS")).unwrap();
        assert_eq!(card_of(&studio), Ok(folder.join("sdmc")));
        assert!(loader_is_off("plugin_loader=false\n") && !loader_is_off("plugin_loader=true\nplugin_loader\\default=false\n"));
        let _ = std::fs::remove_dir_all(&folder);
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
        let devkitpro = PathBuf::from(usual_devkitpro());
        assert_eq!(check_devkitpro(&devkitpro), Ok(()));
        let shell = shell_of(&devkitpro);
        let more = format!(" DEST='{}'", folder.to_string_lossy().replace('\\', "/"));
        let (sdmc, installed) = (folder.clone(), folder.join(PLUGIN_FILE));
        let source = Source::Build { shell: shell.clone(), plugin: plugin.into(), devkitpro, more };
        let job = Job { source, target: Game::X, sdmc, installed, emulator: shell.to_string_lossy().to_string(), game: "--version".into(), console: None };
        let shared = Shared::default();
        start(&shared, job, || {}).unwrap().join().unwrap();
        let progress = lock(&shared);
        assert_eq!(progress.phase, Phase::Started, "{}", progress.lines.join("\n"));
        assert!(folder.join("gen6_studio_plugin.3gx").is_file(), "{}", progress.lines.join("\n"));
        drop(progress);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
