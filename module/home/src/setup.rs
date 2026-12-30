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

//! The button "Set up everything": does all that a program can do to make the button "Run" ready (git, the plugin, the tools of
//! devkitPro), then lists what only the user can do. The list is checked again at each frame, so a step goes green as soon as
//! it is done.

use crate::run;
use crate::update;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// The source of the program 3gxtool for the package manager of devkitPro, as the guide of the plugin gives it.
const GXTOOL_SOURCE: &str = "[thepixellizeross-lib]
Server = https://thepixellizeross.gitlab.io/packages/any
SigLevel = Optional

[thepixellizeross-win]
Server = https://thepixellizeross.gitlab.io/packages/x86_64/win
SigLevel = Optional
";

/// One line of the list.
pub(crate) struct Step {
    pub(crate) title: &'static str,
    pub(crate) done: bool,
    /// What to do when it is not done.
    pub(crate) how: String,
    /// A page that helps: its name and its address.
    pub(crate) link: Option<(&'static str, &'static str)>,
}

#[derive(Default)]
struct Progress {
    working: bool,
    lines: Vec<String>,
    /// true once the work ended and the page has not read it yet.
    ended: bool,
}

type Shared = Arc<Mutex<Progress>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The text of the file of the package manager with the source of 3gxtool, or nothing when it has it.
fn with_gxtool_source(options: &str) -> Option<String> {
    (!options.contains("[thepixellizeross-win]")).then(|| format!("{}\n\n{GXTOOL_SOURCE}", options.trim_end()))
}

/// Installs the 3DS tools and 3gxtool with the package manager of devkitPro (Windows).
fn install_tools(devkitpro: &Path) -> Result<(), String> {
    let file = devkitpro.join("msys2/etc/pacman.conf");
    let options = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    if let Some(new) = with_gxtool_source(&options) {
        std::fs::write(&file, new).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    let mut shell = update::quiet(run::shell_of(devkitpro));
    shell.args(["-lc", "pacman -Sy --noconfirm --needed 3ds-dev 3gxtool"]).env("MSYSTEM", "MSYS");
    update::output_of(shell, devkitpro).map(|_| ())
}

/// The part that needs no user: git, the plugin, the tools.
fn work(shared: &Shared, plugin: Option<PathBuf>, devkitpro: Option<PathBuf>, repaint: &dyn Fn()) {
    let say = |line: &str| {
        lock(shared).lines.push(line.to_string());
        repaint();
    };
    if !update::has_git() {
        if cfg!(windows) {
            say("Installing git: answer the questions of its window.");
            if let Err(why) = update::install_git() {
                say(&why);
            }
        }
    }
    if let Some(folder) = plugin {
        if !update::has_git() {
            say("The plugin waits for git.");
        } else {
            say("Downloading the plugin...");
            let into = folder.parent().unwrap_or(&folder).to_path_buf();
            match update::git(&into, &["clone", run::PLUGIN_REPOSITORY, &folder.to_string_lossy()]) {
                Ok(_) => say("The plugin is downloaded."),
                Err(why) => say(&why),
            }
        }
    }
    if let Some(devkitpro) = devkitpro {
        say("Installing the 3DS tools and 3gxtool (a few minutes)...");
        match install_tools(&devkitpro) {
            Ok(()) => say("The tools are installed."),
            Err(why) => say(&why),
        }
    }
}

#[derive(Default)]
pub(crate) struct Setup {
    shared: Shared,
    /// true while the card shows.
    pub(crate) open: bool,
}

impl Setup {
    /// Starts the work. `plugin`: the folder to download the plugin to, when there is none. `devkitpro`: its folder, when it
    /// is there but lacks a tool that can be installed.
    pub(crate) fn start(&mut self, ctx: &egui::Context, plugin: Option<PathBuf>, devkitpro: Option<PathBuf>) {
        self.open = true;
        {
            let mut progress = lock(&self.shared);
            if progress.working {
                return;
            }
            *progress = Progress { working: true, ..Default::default() };
        }
        let (shared, ctx) = (self.shared.clone(), ctx.clone());
        std::thread::spawn(move || {
            work(&shared, plugin, devkitpro, &|| ctx.request_repaint());
            let mut progress = lock(&shared);
            (progress.working, progress.ended) = (false, true);
            drop(progress);
            ctx.request_repaint();
        });
    }

    /// true one time after the work ended: the page then reads the new folders.
    pub(crate) fn take_end(&mut self) -> bool {
        std::mem::take(&mut lock(&self.shared).ended)
    }

    /// The card: what the work does, then the list.
    pub(crate) fn card(&mut self, ui: &mut egui::Ui, steps: &[Step]) {
        widget::card(ui, |ui| {
            ui.set_width(680.0_f32.min(ui.available_width()));
            let left = steps.iter().filter(|step| !step.done).count();
            ui.horizontal(|ui| {
                ui.label(widget::title("Set up"));
                if left == 0 {
                    widget::badge(ui, "Everything is ready: press Run", color::GREEN);
                } else {
                    widget::badge(ui, &format!("{left} left"), color::amber());
                }
                if widget::button(ui, "Close") {
                    self.open = false;
                }
            });
            let progress = lock(&self.shared);
            for line in &progress.lines {
                ui.label(widget::hint(line));
            }
            if progress.working {
                ui.spinner();
            }
            drop(progress);
            for step in steps {
                ui.horizontal(|ui| {
                    widget::badge(ui, if step.done { "Done" } else { "To do" }, if step.done { color::GREEN } else { color::amber() });
                    ui.label(step.title);
                    if let (false, Some((name, address))) = (step.done, step.link) {
                        ui.hyperlink_to(name, address);
                    }
                });
                if !step.done {
                    ui.label(widget::hint(&step.how));
                }
            }
        });
        ui.add_space(8.0);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_source_of_3gxtool_is_added_once() {
        let new = with_gxtool_source("[dkp-libs]\nServer = x\n").unwrap();
        assert!(new.starts_with("[dkp-libs]\nServer = x\n\n[thepixellizeross-lib]"));
        assert_eq!(with_gxtool_source(&new), None);
    }
}
