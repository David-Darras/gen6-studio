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

//! All the cries at once: every cry goes to a folder of the computer as a sound file, and the files of a folder replace the cries that
//! they name. The name of a file is `cry_<species>_<form>.wav` (or `.mp3`), as in `cry_0025_0.wav`.

use crate::cry_tab::{cry_path, CryTab, RATE};
use gen6_core::{Dump, Garc, SdCard};
use gen6_cry::{archive, sound, Sound, ARCHIVE};
use gen6_ui::task::{Outcome, Progress};
use std::collections::BTreeMap;
use std::path::Path;

/// The cries that the game has, each one once: the file of the archive, and the first species and form that use it.
fn cries() -> BTreeMap<u32, (usize, usize)> {
    let mut found = BTreeMap::new();
    for species in gen6_species_base::extras::species_ids() {
        for form in 0..32 {
            if let Some((_, voice)) = CryTab::kinds(species, form).first() {
                found.entry(voice.wave).or_insert((species, form));
            }
        }
    }
    found
}

/// The sound of a cry as the user has it: the SD card first, then the game.
fn current(game: &Garc, sd: Option<&SdCard>, file: u32) -> Option<Sound> {
    let on_card = sd.and_then(|sd| sd.read(&cry_path(file))).and_then(|bytes| archive::read_archive(&bytes).ok());
    on_card.or_else(|| archive::read_archive(game.first_file(file as usize)?).ok())
}

/// The bytes of a sound file.
fn encode(sound: &Sound, wav: bool) -> Result<Vec<u8>, String> {
    if wav {
        return Ok(sound::write_wav(sound));
    }
    gen6_music::mp3::write_mp3(&gen6_music::bcstm::Music { rate: sound.rate, channels: vec![sound.samples.clone()], loop_start: None })
}

/// Writes every cry in a folder of the computer.
pub fn export_all(dump: &Dump, sd: Option<&SdCard>, folder: &Path, wav: bool, progress: &Progress) -> Outcome {
    let game = Garc::open(&dump.archive(ARCHIVE))?;
    let cries = cries();
    progress.set_total(cries.len());
    let mut written = 0;
    for (file, (species, form)) in cries {
        if let Some(sound) = current(&game, sd, file) {
            let path = folder.join(format!("cry_{species:04}_{form}.{}", if wav { "wav" } else { "mp3" }));
            std::fs::write(&path, encode(&sound, wav)?).map_err(|e| format!("{}: {e}", path.display()))?;
            written += 1;
        }
        if !progress.step() {
            break;
        }
    }
    Ok(format!("{written} cries written in {}.", folder.display()))
}

/// The species and the form of the name of a sound file of an export.
fn named(path: &Path) -> Option<(usize, usize)> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if extension != "wav" && extension != "mp3" {
        return None;
    }
    let (species, form) = path.file_stem()?.to_str()?.strip_prefix("cry_")?.split_once('_')?;
    Some((species.parse().ok()?, form.parse().ok()?))
}

/// Gives their new cry to the species that the sound files of a folder name, and writes the cries on the SD card. A file that sounds
/// like the cry of now changes nothing: an export can come back as it is.
pub fn import_all(dump: &Dump, sd: &SdCard, folder: &Path, progress: &Progress) -> Outcome {
    let game = Garc::open(&dump.archive(ARCHIVE))?;
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().map(|entry| entry.path()).filter(|path| named(path).is_some()).collect();
    files.sort();
    if files.is_empty() {
        return Err("No file of this folder has a name like cry_0025_0.wav.".into());
    }
    progress.set_total(files.len());
    let (mut changed, mut problems) = (0, Vec::new());
    for path in &files {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let done = (|| -> Result<bool, String> {
            let (species, form) = named(path).ok_or("a wrong name")?;
            let voice = CryTab::kinds(species, form).first().map(|(_, voice)| *voice).ok_or("the game has no cry for this species")?;
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let made = sound::resample(&sound::read(&bytes)?, RATE);
            // The same sound as now, as the export wrote it.
            let wav = name.to_ascii_lowercase().ends_with(".wav");
            if current(&game, Some(sd), voice.wave).is_some_and(|now| encode(&now, wav).is_ok_and(|same| same == bytes)) {
                return Ok(false);
            }
            if made.samples.len() < 100 {
                return Err("this sound is too short".into());
            }
            let built = archive::build_archive(&made);
            if built.len() > gen6_cry::MAX_ARCHIVE_BYTES {
                return Err(format!("{:.1} seconds: a cry lasts {} seconds at most", made.seconds(), gen6_cry::MAX_SECONDS));
            }
            sd.write(&cry_path(voice.wave), &built)?;
            Ok(true)
        })();
        match done {
            Ok(true) => changed += 1,
            Ok(false) => {}
            Err(message) => problems.push(format!("{name}: {message}")),
        }
        if !progress.step() {
            break;
        }
    }
    match problems.first() {
        None => Ok(format!("{changed} cries changed.")),
        Some(first) => Err(format!("{changed} cries changed. {} file(s) were not taken, the first one: {first}", problems.len())),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_name_of_a_file_says_its_species_and_its_form() {
        assert_eq!(named(Path::new("a/cry_0025_0.wav")), Some((25, 0)));
        assert_eq!(named(Path::new("cry_0479_5.MP3")), Some((479, 5)));
        assert_eq!(named(Path::new("cry_0025.wav")), None);
        assert_eq!(named(Path::new("cry_0025_0.ogg")), None);
    }

    /// With the dump: every cry goes out and comes back without a change, and another sound for one species changes one cry.
    #[test]
    fn all_the_cries_go_out_and_come_back() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let outer = std::env::temp_dir().join(format!("gen6_cry_bulk_{}", std::process::id()));
        let sounds = outer.join("sounds");
        std::fs::create_dir_all(&sounds).unwrap();
        // The card has its own folder: Studio moves the loose files of a card into the folder of a game.
        std::fs::create_dir_all(outer.join("card")).unwrap();
        let sd = SdCard::open(outer.join("card").to_str().unwrap()).unwrap();
        let progress = Progress::default();
        let message = export_all(&dump, Some(&sd), &sounds, true, &progress).unwrap();
        assert!(sounds.join("cry_0001_0.wav").is_file() && sounds.join("cry_0721_0.wav").is_file(), "{message}");
        assert_eq!(progress.fraction(), 1.0);
        assert_eq!(import_all(&dump, &sd, &sounds, &Progress::default()).unwrap(), "0 cries changed.");
        // Another sound for Pikachu.
        let tone = sound::write_wav(&Sound { rate: 22050, samples: (0..11_025).map(|i| ((i as f64 / 22050.0 * 500.0 * std::f64::consts::TAU).sin() * 8000.0) as i16).collect() });
        std::fs::write(sounds.join("cry_0025_0.wav"), tone).unwrap();
        assert_eq!(import_all(&dump, &sd, &sounds, &Progress::default()).unwrap(), "1 cries changed.");
        let _ = std::fs::remove_dir_all(&outer);
    }
}
