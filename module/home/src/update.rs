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

//! The button "Update": starts the newest Gen6 Studio and closes this one. A published program (built by GitHub for a tag)
//! downloads the newest release. A program built from the sources gets them with git and builds again. The sources of the
//! plugin, when there are some, are updated with git in both cases.
//!
//! Windows does not let a program that runs be replaced, but it lets it be renamed: the files of the running program are
//! renamed before the new ones are written, and get their names back if it fails.

use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

/// The package of the program.
const PACKAGE: &str = "gen6-studio";
/// The file of the build folder that says that the last build of an update did not end well.
const PENDING: &str = "update_pending";
/// The number of lines of an error that show.
const ERROR_LINES: usize = 8;

/// Where the last update is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    /// What it does now.
    Working(&'static str),
    Done,
    Failed(String),
}

#[derive(Default)]
struct Progress {
    phase: Phase,
    /// What happened, one line each.
    notes: Vec<String>,
}

type Shared = Arc<Mutex<Progress>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// A program without a window of its own on Windows.
pub(crate) fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command.stdin(Stdio::null());
    command
}

/// The last lines of a text.
fn last_lines(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let lines: Vec<&str> = text.trim().lines().collect();
    lines[lines.len().saturating_sub(ERROR_LINES)..].join("\n")
}

/// Runs a program in a folder. Gives what it wrote, or the end of its error.
pub(crate) fn output_of(mut command: Command, folder: &Path) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().to_string();
    let output = command.current_dir(folder).output().map_err(|e| format!("{program} did not start: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(last_lines(&output.stderr))
    }
}

/// The program git. Windows does not give it to a program that was open before its installation: its usual place is tried too.
fn git_program() -> PathBuf {
    let usual = Path::new("C:/Program Files/Git/cmd/git.exe");
    if cfg!(windows) && quiet("git").arg("--version").output().is_err() && usual.is_file() {
        usual.to_path_buf()
    } else {
        PathBuf::from("git")
    }
}

/// true when git is installed.
pub(crate) fn has_git() -> bool {
    quiet(git_program()).arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Installs git with winget (Windows), in a window where the user sees it and answers its questions. Returns when it ended.
pub(crate) fn install_git() -> Result<(), String> {
    let ended = quiet("cmd").args(["/C", "start", "Install git", "/WAIT", "winget", "install", "--id", "Git.Git", "-e", "--source", "winget"]).status();
    ended.map(|_| ()).map_err(|e| format!("winget did not start: {e}. Download git from https://git-scm.com/downloads"))
}

pub(crate) fn git(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let mut command = quiet(git_program());
    // Git never waits for a name or a password: nothing could give them.
    command.args(arguments).env("GIT_TERMINAL_PROMPT", "0");
    output_of(command, folder)
}

/// Gets the latest version of a folder of git. Gives true when it brought something. The files that the user changed are never
/// lost: git refuses, and the message says why.
fn pull(folder: &Path) -> Result<bool, String> {
    if !folder.join(".git").exists() {
        return Err("This folder was not made with git clone.".into());
    }
    let before = git(folder, &["rev-parse", "HEAD"])?;
    git(folder, &["pull", "--ff-only"])?;
    Ok(git(folder, &["rev-parse", "HEAD"])? != before)
}

/// The names of the running program that cargo writes: the program itself, and the one it is made from.
fn built_files(exe: &Path) -> Vec<PathBuf> {
    let mut files = vec![exe.to_path_buf()];
    if let (Some(folder), Some(stem), Some(extension)) = (exe.parent(), exe.file_stem(), exe.extension()) {
        let inner = folder.join("deps").join(stem.to_string_lossy().replace('-', "_")).with_extension(extension);
        if inner.is_file() {
            files.push(inner);
        }
    }
    files
}

/// Renames the files, so that a build can write new ones. Gives the old and the new name of each.
fn move_aside(files: &[PathBuf]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut moved = Vec::new();
    for file in files {
        // The name has the number of the process: an older one can still be in use.
        let aside = file.with_extension(format!("old{}", std::process::id()));
        if let Err(e) = std::fs::rename(file, &aside) {
            put_back(&moved);
            return Err(format!("{}: {e}", file.display()));
        }
        moved.push((file.clone(), aside));
    }
    Ok(moved)
}

/// Gives their names back to the files that the build did not write again.
fn put_back(moved: &[(PathBuf, PathBuf)]) {
    for (file, aside) in moved {
        if !file.exists() {
            let _ = std::fs::rename(aside, file);
        }
    }
}

/// Removes the files that older updates renamed. One that still runs stays.
fn remove_old(files: &[PathBuf]) {
    for file in files {
        let (Some(folder), Some(stem)) = (file.parent(), file.file_stem()) else { continue };
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let old = path.extension().is_some_and(|e| e.to_string_lossy().starts_with("old"));
            if old && path.file_stem() == Some(stem) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// The name of the release of a published program. None: it was built from the sources.
const RELEASE: Option<&str> = option_env!("GEN6_RELEASE");
/// The newest release of the studio, for GitHub.
const LATEST_RELEASE: &str = "https://api.github.com/repos/David-Darras/gen6-studio/releases/latest";
/// The files of the releases, and their first bytes.
const PROGRAM: (&str, &[u8]) = if cfg!(windows) { ("gen6-studio-windows.exe", b"MZ") } else { ("gen6-studio-linux", b"\x7fELF") };

/// The folder of the sources of the studio, as it was at the build.
fn sources_folder() -> Option<&'static Path> {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)
}

/// The folder next to which the plugin goes: the sources of the studio, or the published program itself.
pub(crate) fn studio_folder() -> Option<PathBuf> {
    match RELEASE {
        Some(_) => std::env::current_exe().ok(),
        None => sources_folder().map(Path::to_path_buf),
    }
}

/// Downloads a file. It takes the place of `to` only when it is whole and starts with `start`.
pub(crate) fn download(address: &str, to: &Path, start: &[u8]) -> Result<(), String> {
    let folder = to.parent().ok_or("The file has no folder.")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let part = to.with_extension("part");
    let mut curl = quiet("curl");
    curl.args(["--fail", "--location", "--silent", "--show-error", "--connect-timeout", "30", "--output"]).arg(&part).arg(address);
    let got = output_of(curl, folder).map_err(|why| format!("Not downloaded ({address}): {why}"));
    let checked = got.and_then(|_| {
        let bytes = std::fs::read(&part).map_err(|e| e.to_string())?;
        bytes.starts_with(start).then_some(()).ok_or_else(|| format!("The downloaded file is not right: {address}"))
    });
    let result = checked.and_then(|()| std::fs::rename(&part, to).map_err(|e| format!("{}: {e}", to.display())));
    let _ = std::fs::remove_file(&part);
    result
}

/// The name of the newest release, from the answer of GitHub.
fn release_name(answer: &str) -> Option<&str> {
    let rest = answer.split_once("\"tag_name\"")?.1;
    rest.split('"').nth(1)
}

/// The newest release, when it is not the one of this program. `answer` is the one of GitHub. A program built from the sources has
/// no release, and an answer that does not come blocks nothing.
fn newer_than(current: Option<&str>, answer: impl FnOnce() -> Result<String, String>) -> Option<String> {
    let current = current?;
    let answer = answer().ok()?;
    release_name(&answer).filter(|newest| *newest != current).map(str::to_string)
}

/// Fails when this published studio is old. The plugin that "Run" downloads is the newest one: an old studio can write files that
/// this plugin does not read.
pub(crate) fn check_up_to_date() -> Result<(), String> {
    match newer_than(RELEASE, || gen6_core::online::page(LATEST_RELEASE)) {
        None => Ok(()),
        Some(newest) => Err(format!("Gen6 Studio {newest} is out. Click Update first: the newest plugin needs the newest studio.")),
    }
}

/// Replaces a published program with the newest one. Gives its file, or nothing when it is the newest already.
fn download_release(name: &str) -> Result<Option<PathBuf>, String> {
    let answer = gen6_core::online::page(LATEST_RELEASE)?;
    let newest = release_name(&answer).ok_or("GitHub did not give the name of the newest release.")?;
    if newest == name {
        return Ok(None);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new = exe.with_extension("new");
    let address = format!("https://github.com/David-Darras/gen6-studio/releases/download/{newest}/{}", PROGRAM.0);
    download(&address, &new, PROGRAM.1)?;
    #[cfg(unix)]
    std::fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    remove_old(std::slice::from_ref(&exe));
    let moved = move_aside(std::slice::from_ref(&exe))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        put_back(&moved);
        return Err(format!("{}: {e}", exe.display()));
    }
    Ok(Some(exe))
}

/// Builds the program that runs again, with the same profile. Gives its file.
fn rebuild(studio: &Path) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let profile = exe.parent().filter(|_| exe.starts_with(studio.join("target"))).and_then(|folder| folder.file_name());
    let release = match profile.and_then(|name| name.to_str()) {
        Some("release") => true,
        Some("debug") => false,
        _ => return Err("This program is not in the build folder of its sources. Build it with: cargo run --release".into()),
    };
    let files = built_files(&exe);
    remove_old(&files);
    let moved = move_aside(&files)?;
    let mut cargo = quiet(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo.args(["build", "-p", PACKAGE]);
    if release {
        cargo.arg("--release");
    }
    let built = output_of(cargo, studio).and_then(|_| exe.is_file().then(|| exe.clone()).ok_or_else(|| "The build wrote no program.".to_string()));
    if built.is_err() {
        put_back(&moved);
    }
    built
}

/// The whole update. Gives true when the new program started: this one can close.
fn run(shared: &Shared, plugin: Option<PathBuf>, repaint: &dyn Fn()) -> Result<bool, String> {
    let step = |text| {
        lock(shared).phase = Phase::Working(text);
        repaint();
    };
    let note = |text: String| lock(shared).notes.push(text);

    step("Getting the plugin...");
    note(match plugin.as_deref().map(pull) {
        None => "Plugin: no folder yet. Give it in the card \"Run\".".to_string(),
        Some(Ok(true)) => "Plugin: updated. Press Run to build it.".to_string(),
        Some(Ok(false)) => "Plugin: already the latest version.".to_string(),
        Some(Err(why)) => format!("Plugin: not updated. {why}"),
    });

    step("Getting Gen6 Studio...");
    if let Some(name) = RELEASE {
        let Some(exe) = download_release(name).map_err(|why| format!("Gen6 Studio: not updated. {why}"))? else {
            note("Gen6 Studio: already the latest version.".to_string());
            return Ok(false);
        };
        step("Starting the new version...");
        return start(&exe, exe.parent().unwrap_or(Path::new("."))).map(|()| true);
    }
    let studio = sources_folder().ok_or("The folder of the sources is not known.")?;
    let changed = pull(studio).map_err(|why| format!("Gen6 Studio: not updated. {why}"))?;
    let pending = studio.join("target").join(PENDING);
    if !changed && !pending.exists() {
        note("Gen6 Studio: already the latest version.".to_string());
        return Ok(false);
    }

    step("Building Gen6 Studio (a few minutes)...");
    let _ = std::fs::write(&pending, "");
    let exe = rebuild(studio).map_err(|why| format!("The build failed, this version stays. {why}"))?;
    let _ = std::fs::remove_file(&pending);

    step("Starting the new version...");
    start(&exe, studio).map(|()| true)
}

fn start(exe: &Path, folder: &Path) -> Result<(), String> {
    quiet(exe).current_dir(folder).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| format!("The new version did not start: {e}"))
}

#[derive(Default)]
pub(crate) struct Update {
    shared: Shared,
}

impl Update {
    /// The button. `plugin` is the folder of the plugin, when the user gave one.
    pub(crate) fn button(&mut self, ui: &mut egui::Ui, plugin: impl FnOnce() -> Option<PathBuf>) {
        let working = matches!(lock(&self.shared).phase, Phase::Working(_));
        let (response, clicked) = widget::button_response(ui, "Update", None);
        response.on_hover_text("Gets the latest version of Gen6 Studio (and of the sources of the plugin, when you have them). When Gen6 Studio changed, the new one starts and this one closes.");
        if clicked && !working {
            *lock(&self.shared) = Progress { phase: Phase::Working("Starting..."), notes: Vec::new() };
            let (shared, plugin, ctx) = (self.shared.clone(), plugin(), ui.ctx().clone());
            // The thread closes the window itself: the user can be on another page then.
            std::thread::spawn(move || {
                let result = run(&shared, plugin, &|| ctx.request_repaint());
                let restart = result == Ok(true);
                lock(&shared).phase = result.map_or_else(Phase::Failed, |_| Phase::Done);
                if restart {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                ctx.request_repaint();
            });
        }
    }

    /// What the update does, or what it did. Nothing before the first click.
    pub(crate) fn status(&self, ui: &mut egui::Ui) {
        let progress = lock(&self.shared);
        if let Phase::Working(step) = progress.phase {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(step);
            });
        }
        for note in &progress.notes {
            ui.label(widget::hint(note));
        }
        if let Phase::Failed(why) = &progress.phase {
            ui.label(egui::RichText::new(why).color(color::ROSE));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("gen6_update_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn commit(at: &Path, text: &str) {
        std::fs::write(at.join("file"), text).unwrap();
        git(at, &["add", "file"]).unwrap();
        git(at, &["-c", "user.name=test", "-c", "user.email=test@test", "commit", "-q", "-m", text]).unwrap();
    }

    #[test]
    fn a_pull_says_when_it_brought_something_and_keeps_the_changes_of_the_user() {
        let root = folder("pull");
        let (origin, copy) = (root.join("origin"), root.join("copy"));
        std::fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-q"]).unwrap();
        commit(&origin, "one");
        git(&root, &["clone", "-q", "origin", "copy"]).unwrap();
        assert_eq!(pull(&copy), Ok(false));
        commit(&origin, "two");
        assert_eq!(pull(&copy), Ok(true));
        commit(&origin, "three");
        std::fs::write(copy.join("file"), "mine").unwrap();
        assert!(pull(&copy).is_err());
        assert_eq!(std::fs::read_to_string(copy.join("file")).unwrap(), "mine");
        assert!(pull(&root).unwrap_err().contains("git clone"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_download_replaces_a_file_only_when_it_is_right() {
        let root = folder("download");
        std::fs::write(root.join("source"), "3GX$ new").unwrap();
        let address = format!("file:///{}", root.join("source").to_string_lossy().replace('\\', "/").trim_start_matches('/'));
        let to = root.join("card").join("plugin.3gx");
        download(&address, &to, b"3GX$").unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"3GX$ new");
        std::fs::write(root.join("source"), "<html>").unwrap();
        assert!(download(&address, &to, b"3GX$").is_err());
        assert!(download(&format!("{address}_no"), &to, b"3GX$").is_err());
        assert_eq!(std::fs::read(&to).unwrap(), b"3GX$ new");
        assert!(!to.with_extension("part").exists());
        assert_eq!(release_name(r#"{"url":"x","tag_name": "v1.2.0","name":"y"}"#), Some("v1.2.0"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_running_program_is_moved_aside_and_put_back() {
        let root = folder("swap");
        std::fs::create_dir_all(root.join("deps")).unwrap();
        let exe = root.join("gen6-studio.exe");
        let inner = root.join("deps").join("gen6_studio.exe");
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&inner, "old").unwrap();
        let files = built_files(&exe);
        assert_eq!(files, [exe.clone(), inner.clone()]);
        // A build that fails writes nothing: the names come back.
        let moved = move_aside(&files).unwrap();
        assert!(!exe.exists() && !inner.exists());
        put_back(&moved);
        assert!(exe.is_file() && inner.is_file());
        // A build that ends well writes new files: they stay, and the old ones go at the next update.
        let moved = move_aside(&files).unwrap();
        std::fs::write(&exe, "new").unwrap();
        std::fs::write(&inner, "new").unwrap();
        put_back(&moved);
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        remove_old(&files);
        assert!(moved.iter().all(|(_, aside)| !aside.exists()) && exe.is_file() && inner.is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_an_old_published_studio_is_stopped() {
        let answer = || Ok(r#"{"tag_name": "v0.2.0"}"#.to_string());
        assert_eq!(newer_than(Some("v0.1.2"), answer), Some("v0.2.0".to_string()));
        assert_eq!(newer_than(Some("v0.2.0"), answer), None);
        // Built from the sources: GitHub is not asked.
        assert_eq!(newer_than(None, || panic!("asked")), None);
        // No connection, or an answer without a release: nothing is blocked.
        assert_eq!(newer_than(Some("v0.1.2"), || Err("offline".to_string())), None);
        assert_eq!(newer_than(Some("v0.1.2"), || Ok("{}".to_string())), None);
    }
}
