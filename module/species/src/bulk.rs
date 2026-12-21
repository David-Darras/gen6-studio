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

//! "Export all" and "Import all" of the files that are not tables: the icons, the cries and the 3D models of the species. Each kind
//! has a folder of its own in the folder that the user chooses.

use crate::cry_bulk;
use crate::icon_tab::IconTab;
use crate::model_tab::ModelTab;
use gen6_core::{Dump, SdCard};
use gen6_ui::task::{Outcome, Progress};
use std::path::Path;

/// The kinds of files, in the order of the check boxes.
pub const KINDS: [(&str, &str); 3] = [("Icons (PNG)", "icons"), ("Cries", "cries"), ("3D models (GLB)", "models")];

/// What the user ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// A tick for each kind of [`KINDS`].
    pub ticked: [bool; 3],
    /// The cries go out as WAV files, else as MP3 files.
    pub wav: bool,
}

impl Default for Choice {
    fn default() -> Self {
        // The models are heavy: the user asks for them.
        Choice { ticked: [true, true, false], wav: false }
    }
}

/// What every work needs: the dump, the SD card and the folder of the model files of the packs.
pub struct Source {
    pub dump: Dump,
    pub sd: Option<SdCard>,
}

/// Joins what each kind says: the work fails when one of them failed.
fn joined(results: Vec<Outcome>) -> Outcome {
    let failed = results.iter().any(|result| result.is_err());
    let text = results.into_iter().map(|result| result.unwrap_or_else(|message| message)).collect::<Vec<_>>().join(" ");
    if failed {
        Err(text)
    } else {
        Ok(text)
    }
}

/// The folder of a kind of files, made when it is not there.
fn folder_of(folder: &Path, kind: usize) -> Result<std::path::PathBuf, String> {
    let path = folder.join(KINDS[kind].1);
    std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Writes the files of the ticked kinds in the folders of a folder of the computer.
pub fn export(source: &Source, folder: &Path, choice: Choice, progress: &Progress) -> Outcome {
    let sd = source.sd.as_ref();
    let mut results = Vec::new();
    for kind in (0..KINDS.len()).filter(|&kind| choice.ticked[kind]) {
        if progress.stopped() {
            break;
        }
        results.push(folder_of(folder, kind).and_then(|inside| match kind {
            0 => IconTab::export_all(&source.dump, sd, &inside, progress),
            1 => cry_bulk::export_all(&source.dump, sd, &inside, choice.wav, progress),
            _ => ModelTab::export_all(&source.dump, sd, &inside, progress),
        }));
    }
    joined(results)
}

/// Reads the folders of the ticked kinds and writes on the SD card what is not the same as now.
pub fn import(source: &Source, folder: &Path, choice: Choice, progress: &Progress) -> Outcome {
    let Some(sd) = source.sd.as_ref() else { return Err("The SD card is not chosen.".into()) };
    let mut results = Vec::new();
    for kind in (0..KINDS.len()).filter(|&kind| choice.ticked[kind]) {
        if progress.stopped() {
            break;
        }
        let inside = folder.join(KINDS[kind].1);
        if !inside.is_dir() {
            results.push(Ok(format!("No folder \"{}\".", KINDS[kind].1)));
            continue;
        }
        results.push(match kind {
            0 => IconTab::import_all(&source.dump, sd, &inside, progress),
            1 => cry_bulk::import_all(&source.dump, sd, &inside, progress),
            _ => ModelTab::import_all(&source.dump, sd, &inside, progress),
        });
    }
    joined(results)
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: the icons go out and come back without a change, and another picture changes one icon.
    #[test]
    fn all_the_icons_go_out_and_come_back() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let outer = std::env::temp_dir().join(format!("gen6_bulk_icons_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outer);
        std::fs::create_dir_all(outer.join("sd")).unwrap();
        std::fs::create_dir_all(outer.join("out")).unwrap();
        let sd = SdCard::open_with(outer.join("sd").to_str().unwrap(), None).unwrap();
        let source = Source { dump: Dump::open(&root).unwrap(), sd: Some(sd) };
        let choice = Choice { ticked: [true, false, false], wav: false };
        let message = export(&source, &outer.join("out"), choice, &Progress::default()).unwrap();
        let icons = outer.join("out").join("icons");
        assert!(icons.join("icon_0001_0.png").is_file() && icons.join("icon_0721_0.png").is_file(), "{message}");
        assert_eq!(import(&source, &outer.join("out"), choice, &Progress::default()).unwrap(), "0 icons changed.");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([255, 0, 0, 255])).save(icons.join("icon_0025_0.png")).unwrap();
        assert_eq!(import(&source, &outer.join("out"), choice, &Progress::default()).unwrap(), "1 icons changed.");
        let _ = std::fs::remove_dir_all(&outer);
    }

    /// With the dump: the model of one species goes out as a file, and the same file changes nothing when it comes back.
    #[test]
    fn a_model_that_is_the_same_is_not_imported() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let outer = std::env::temp_dir().join(format!("gen6_bulk_models_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outer);
        std::fs::create_dir_all(outer.join("sd")).unwrap();
        std::fs::create_dir_all(outer.join("models")).unwrap();
        let dump = Dump::open(&root).unwrap();
        let mut tab = ModelTab::default();
        tab.open(&dump);
        let file = tab.glb(1, 0).expect("Bulbasaur has a model").unwrap();
        std::fs::write(outer.join("models").join("pm0001_0.glb"), file).unwrap();
        let sd = SdCard::open_with(outer.join("sd").to_str().unwrap(), None).unwrap();
        assert_eq!(ModelTab::import_all(&dump, &sd, &outer.join("models"), &Progress::default()).unwrap(), "0 models changed.");
        // The model of another species in that place: one model changes, and the next export gives the new one.
        let other = tab.glb(4, 0).expect("Charmander has a model").unwrap();
        std::fs::write(outer.join("models").join("pm0001_0.glb"), other).unwrap();
        assert_eq!(ModelTab::import_all(&dump, &sd, &outer.join("models"), &Progress::default()).unwrap(), "1 models changed.");
        assert!(sd.models_folder().join("0.raw").is_file());
        let _ = std::fs::remove_dir_all(&outer);
    }
}
