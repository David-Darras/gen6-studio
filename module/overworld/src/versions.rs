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

//! The versions of the maps: copies of the files of the maps as they are at one moment, kept on the computer (not on
//! the SD card), that can be put back.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use eframe::egui;

/// The folders of the maps that a version holds.
const KINDS: [&str; 4] = ["land", "area", "matrix", "zone"];
/// The file of a version that holds its name.
const NAME_FILE: &str = "name.txt";

pub struct Version {
    pub number: u32,
    pub name: String,
    made: Option<SystemTime>,
}

/// What the panel asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Save,
    Restore(u32),
    Delete(u32),
}

/// The folder of the versions.
pub fn folder() -> PathBuf {
    crate::config::folder().join("map-versions")
}

/// The versions, the newest first.
pub fn list(root: &Path) -> Vec<Version> {
    let mut found: Vec<Version> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let number: u32 = entry.file_name().to_str()?.parse().ok()?;
            let name = entry.path().join(NAME_FILE);
            Some(Version { number, name: std::fs::read_to_string(&name).unwrap_or_default(), made: std::fs::metadata(&name).and_then(|m| m.modified()).ok() })
        })
        .collect();
    found.sort_by_key(|v| std::cmp::Reverse(v.number));
    found
}

fn copy_files(from: &Path, to: &Path) -> Result<(), String> {
    let error = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let entries = match std::fs::read_dir(from) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(error(from, e)),
    };
    std::fs::create_dir_all(to).map_err(|e| error(to, e))?;
    for entry in entries {
        let path = entry.map_err(|e| error(from, e))?.path();
        if let (true, Some(name)) = (path.is_file(), path.file_name()) {
            std::fs::copy(&path, to.join(name)).map_err(|e| error(&path, e))?;
        }
    }
    Ok(())
}

/// Keeps the files of the maps as a new version. Returns its number.
pub fn save(export_dir: &str, root: &Path, name: &str) -> Result<u32, String> {
    let number = list(root).first().map_or(0, |v| v.number) + 1;
    // Under another name until all the files are there: a version that is cut in the middle is not one.
    let making = root.join(format!("{number}.making"));
    let _ = std::fs::remove_dir_all(&making);
    std::fs::create_dir_all(&making).map_err(|e| format!("{}: {e}", making.display()))?;
    for kind in KINDS {
        copy_files(&crate::plugin_dir::maps(export_dir, kind), &making.join(kind))?;
    }
    std::fs::write(making.join(NAME_FILE), name.trim()).map_err(|e| format!("{}: {e}", making.display()))?;
    std::fs::rename(&making, root.join(number.to_string())).map_err(|e| format!("{}: {e}", making.display()))?;
    Ok(number)
}

/// Puts the files of a version back in place of the ones of the maps. The files of now are kept first, as a version of
/// their own, whose number is returned.
pub fn restore(export_dir: &str, root: &Path, number: u32) -> Result<u32, String> {
    let version = root.join(number.to_string());
    if !version.join(NAME_FILE).is_file() {
        return Err(format!("the version {number} is not there"));
    }
    let targets: Vec<(PathBuf, &str)> = KINDS.iter().map(|&kind| (crate::plugin_dir::maps(export_dir, kind), kind)).collect();
    if targets.iter().any(|(target, _)| !target.is_absolute()) {
        return Err("the folder of the SD card is not known".into());
    }
    let kept = save(export_dir, root, &format!("before restoring version {number}"))?;
    for (target, kind) in targets {
        // The files that are newer than the version go: the folder becomes the one of the version.
        for entry in std::fs::read_dir(&target).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_file() {
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        copy_files(&version.join(kind), &target)?;
    }
    Ok(kept)
}

pub fn delete(root: &Path, number: u32) -> Result<(), String> {
    let version = root.join(number.to_string());
    std::fs::remove_dir_all(&version).map_err(|e| format!("{}: {e}", version.display()))
}

/// How long ago, in words.
fn age(made: Option<SystemTime>) -> String {
    let Some(seconds) = made.and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()) else { return String::new() };
    match seconds {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

/// The part of the panel about the versions. `name` is the name of the version that the next save makes.
pub fn panel(ui: &mut egui::Ui, versions: &[Version], name: &mut String) -> Option<Request> {
    let mut request = None;
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(name).hint_text("Name, for example: before the signs").desired_width(220.0));
        if gen6_ui::widget::button(ui, "Save a version (Ctrl+Alt+S)") {
            request = Some(Request::Save);
        }
    });
    if versions.is_empty() {
        ui.label("No version yet.");
    }
    egui::ScrollArea::vertical().id_salt("map_versions").max_height(160.0).show(ui, |ui| {
        for version in versions {
            ui.horizontal(|ui| {
                if gen6_ui::widget::button(ui, "Restore") {
                    request = Some(Request::Restore(version.number));
                }
                if gen6_ui::widget::button(ui, "Delete") {
                    request = Some(Request::Delete(version.number));
                }
                ui.label(format!("{}. {}  ({})", version.number, if version.name.is_empty() { "no name" } else { &version.name }, age(version.made)));
            });
        }
    });
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_puts_the_maps_back_as_they_were() {
        let base = std::env::temp_dir().join("gen6_versions_test");
        let _ = std::fs::remove_dir_all(&base);
        let export = base.join("sd");
        let export_dir = export.to_str().unwrap();
        let root = base.join("versions");
        let land = crate::plugin_dir::maps(export_dir, "land");
        // The test is about its own folder, never about the SD card of the user.
        if !land.starts_with(&base) {
            return;
        }
        std::fs::create_dir_all(&land).unwrap();
        std::fs::write(land.join("857.bin"), "before").unwrap();
        assert_eq!(save(export_dir, &root, "before the signs").unwrap(), 1);
        std::fs::write(land.join("857.bin"), "signs").unwrap();
        std::fs::write(land.join("858.bin"), "new").unwrap();
        assert_eq!(restore(export_dir, &root, 1).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(land.join("857.bin")).unwrap(), "before");
        assert!(!land.join("858.bin").exists());
        // What was there before the restore can come back too.
        restore(export_dir, &root, 2).unwrap();
        assert_eq!(std::fs::read_to_string(land.join("857.bin")).unwrap(), "signs");
        assert_eq!(list(&root)[2].name, "before the signs");
        delete(&root, 1).unwrap();
        assert_eq!(list(&root).len(), 2);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_version_is_saved_and_restored_with_the_keys_only() {
        let ctx = egui::Context::default();
        let versions = [Version { number: 1, name: "before the signs".into(), made: None }];
        let mut name = String::new();
        let mut asked = Vec::new();
        let mut frame = |key: Option<egui::Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }).into_iter().collect();
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    // As in the application: the page has the keys, and moves from a widget to the next one.
                    gen6_ui::widget::set_page_focus(ui.ctx(), true);
                    gen6_ui::widget::update_navigation(ui);
                    asked.extend(panel(ui, &versions, &mut name));
                });
            });
        };
        frame(None);
        // The name, then the button that saves, then the one that restores.
        for key in [egui::Key::Tab, egui::Key::Tab, egui::Key::Enter, egui::Key::Tab, egui::Key::Enter] {
            frame(Some(key));
            frame(None);
        }
        assert_eq!(asked, [Request::Save, Request::Restore(1)]);
    }
}
