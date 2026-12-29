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

//! The installed packs: the registry of numbers and the files that the plugin reads.
//!
//! On the SD card, in `gen6-studio/species/`:
//!
//! | File | Content |
//! | --- | --- |
//! | `registry.json` | the number of each species, in the order of installation, and the forms |
//! | `packs/<id>.gen6pack` | a copy of each installed pack, with its models |
//! | `table.bin` | the table that the plugin reads (see [`crate::table`]) |
//!
//! The models of the packs go to `species/model` of the folder of the studio of the SD card, in the form that the plugin reads:
//! see [`Library::write_models`].
//!
//! A number never changes. A removed pack keeps its places in the registry: the species and the forms of the pack stay in the
//! table as empty entries, so the numbers of the other species and the save files stay valid. Installing the same pack
//! again gives its numbers back.

use crate::pack::{ModelRef, ModelReplacement, Pack, PackForm, Ref, MODEL_FILES};
use crate::table::{FormRecord, SpeciesRecord, Table, FIRST_SPECIES};
use gen6_core::{Dump, Garc, SdCard};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The folder of the species files, in the folder of the studio on the SD card.
pub const FOLDER: &str = "species";
pub const REGISTRY_PATH: &str = "species/registry.json";
pub const TABLE_PATH: &str = "species/table.bin";
/// The Gigantamax forms, that a Pokémon takes when it uses Dynamax (see [`Library::gigantamax`]).
pub const GIGANTAMAX_PATH: &str = "species/gigantamax.bin";
/// The Pokémon that the DNA Splicers fuse (see [`Library::fusions`]).
pub const FUSIONS_PATH: &str = "species/fusions.csv";
/// The moves of the forms that do not learn the moves of their species (see [`Library::form_moves`]).
pub const FORM_MOVES_PATH: &str = "species/form_moves.bin";

/// The most species and forms that the plugin can hold. A pack that goes over is refused.
pub const MAX_SPECIES: usize = 384;
pub const MAX_FORMS: usize = 384;

/// The species whose model slots hold the models of the packs (the *carriers*): Victini and Volcanion. A carrier has the form
/// 0 (its own model) and the forms 1 to 254: the list of the models of the game keeps the number of slots in one byte, so a
/// carrier has 255 slots at most. The second carrier is the form number 256 and more in `model_form`.
pub const CARRIERS: [u16; 2] = [494, 721];
/// The models that a carrier holds besides its own model.
pub const MODELS_PER_CARRIER: usize = 254;
/// The most models that the packs can hold.
pub const MAX_MODELS: usize = MODELS_PER_CARRIER * CARRIERS.len();
/// The archive of the models of the Pokémon.
pub const MODEL_ARCHIVE: usize = 8;
/// The archive of the data of the species, and where a file of it has the number of forms.
const SPECIES_DATA_ARCHIVE: usize = 195;
const FORM_COUNT: usize = 0x20;
/// The most bytes that a screen loads for a model of X and Y: the models of the game stay under it. A model of a pack that goes over it
/// gets lighter motions, because the PC of the game keeps only 0x310000 bytes for a model and freezes when it needs more.
const LARGEST_MODEL: usize = 2_800_000;
/// The places of the textures (the normal colors, then the shiny ones) among the 8 files of a model.
const TEXTURE_FILES: std::ops::RangeInclusive<usize> = 2..=3;
/// The place of the battle motions among the 8 files of a model.
const BATTLE_MOTION_FILE: usize = 5;
/// The place of the Pokémon-Amie motions among the 8 files of a model.
const AMIE_MOTION_FILE: usize = 6;
/// The list of the models (the file 0 of the archive) has 722 entries of 4 bytes for the species (first slot u16, number of
/// slots u8, flags u8), then 2 bytes for each slot (flags u8, `sub_from` u8). A slot that has no entry reads what follows
/// the list in memory, so every new slot needs its entry.
const SPECIES_ENTRIES: usize = 722;

/// A model file of a pack as the engine of the game reads it: the first file of a model (the model and its shadow) gets the fields that
/// the models of the game have (see `gen6_core::model::normalize_for_engine`) and the repairs of its looks. The files of the motions have each motion one time, so that
/// a model fits in the memory of the PC of the game. The other files stay as they are.
fn engine_ready(file: usize, bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if file == BATTLE_MOTION_FILE || file == AMIE_MOTION_FILE {
        return gen6_modelport::motion::share_motions(bytes).map_or(std::borrow::Cow::Borrowed(bytes), std::borrow::Cow::Owned);
    }
    if file != 0 {
        return std::borrow::Cow::Borrowed(bytes);
    }
    let ready = match gen6_core::model::normalize_pack_for_engine(bytes) {
        Ok(Some(changed)) => std::borrow::Cow::Owned(changed),
        _ => std::borrow::Cow::Borrowed(bytes),
    };
    match gen6_modelport::repair::looks(&ready) {
        Ok(Some(changed)) => std::borrow::Cow::Owned(changed),
        _ => ready,
    }
}

/// What the conversion of a model to the form of X and Y takes from the game: the models that lend their materials, the shadow
/// model and the motion packs. The species is Pikachu.
struct OlderTemplates {
    templates: gen6_modelport::convert::Templates,
}

impl OlderTemplates {
    fn read(archive: &Garc, list: &[u8]) -> Result<OlderTemplates, String> {
        let file = |species: u32, file: usize| -> Result<Vec<u8>, String> {
            let at = (species as usize - 1) * 4;
            let first = list.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]]))).ok_or("The list of the models is cut.")?;
            game_file(archive, gen6_core::game::Game::model_file(first) + file).ok_or_else(|| format!("The model of the species {species} is cut."))
        };
        const TEMPLATE: u32 = 25;
        let pool = gen6_modelport::convert::POOL.iter().map(|&species| file(species, 0)).collect::<Result<Vec<_>, _>>()?;
        let (battle, amie) = (file(TEMPLATE, 5)?, file(TEMPLATE, 6)?);
        let templates = gen6_modelport::convert::Templates::open(&file(TEMPLATE, 0)?, &pool, &battle, &amie)?.with_touch(&file(TEMPLATE, 4)?)?;
        Ok(OlderTemplates { templates })
    }
}

/// The 8 files of a model of a pack as the open game reads them: X and Y take their own form of the files.
fn for_game(files: Vec<Vec<u8>>, older: Option<&OlderTemplates>, name: &str) -> Result<Vec<Vec<u8>>, String> {
    let Some(older) = older else { return Ok(files) };
    let is_older = files.first().and_then(|pack| gen6_modelport::pc::entries(pack).ok()).and_then(|parts| parts.first().copied()).is_some_and(gen6_modelport::older::is_older);
    if is_older {
        return Ok(files);
    }
    gen6_modelport::older::model_files(&files, &older.templates).map_err(|e| format!("The model '{name}' cannot go to X and Y: {e}"))
}

/// The file of the folder of the models that says that each file that a choice changed has its copy.
const COPIES_MARK: &str = "copies";

/// The file of the folder of the models that says how each model was made (see [`Marks`]).
const MARKS_FILE: &str = "marks.json";

/// How the models of the folder were made. A model whose source and files did not change is not converted again: with large packs, the
/// conversion of all the models takes a long time.
#[derive(Default, Serialize, Deserialize)]
struct Marks {
    /// The program and the archive of the game that made the files. When one of them changes, all the models are made again.
    maker: String,
    /// The models, by the number of their first file.
    models: std::collections::BTreeMap<usize, ModelMark>,
}

#[derive(Clone, Serialize, Deserialize)]
struct ModelMark {
    /// See `ModelReader::mark`.
    source: String,
    /// The size and the date of each file.
    files: Vec<(u64, u64)>,
}

/// The size and the date (in nanoseconds) of a file.
fn size_and_date(path: &Path) -> Option<(u64, u64)> {
    let data = std::fs::metadata(path).ok()?;
    let date = data.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((data.len(), u64::try_from(date.as_nanos()).ok()?))
}

/// The program that runs and the archive of the models of the game. Empty when one of them is not known: then no model is kept.
fn maker(archive: &Path) -> String {
    let program = std::env::current_exe().ok().and_then(|path| size_and_date(&path));
    match (program, size_and_date(archive)) {
        (Some(program), Some(game)) => format!("{program:?} {} {game:?}", archive.display()),
        _ => String::new(),
    }
}

/// The most models that are converted at the same time.
const MOST_THREADS: usize = 8;

/// Runs `work` for each item with some threads, and gives the results in the order of the items. The first error stops the work. Each
/// thread has its own `State` (for example its open files).
fn in_parallel<T: Sync, R: Send, State: Default>(items: &[T], work: impl Fn(&mut State, &T) -> Result<R, String> + Sync) -> Result<Vec<R>, String> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(MOST_THREADS).min(items.len());
    let (next, is_stopped) = (AtomicUsize::new(0), AtomicBool::new(false));
    let run = || -> Result<Vec<(usize, R)>, String> {
        let mut state = State::default();
        let mut done = Vec::new();
        while !is_stopped.load(Ordering::Relaxed) {
            let place = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(place) else { break };
            match work(&mut state, item) {
                Ok(result) => done.push((place, result)),
                Err(message) => {
                    is_stopped.store(true, Ordering::Relaxed);
                    return Err(message);
                }
            }
        }
        Ok(done)
    };
    let parts = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        workers.into_iter().map(|worker| worker.join().map_err(|_| "A part of the work stopped without an answer.".to_string())?).collect::<Vec<_>>()
    });
    let mut all: Vec<(usize, R)> = parts.into_iter().collect::<Result<Vec<_>, String>>()?.into_iter().flatten().collect();
    all.sort_unstable_by_key(|(place, _)| *place);
    Ok(all.into_iter().map(|(_, result)| result).collect())
}

/// The first files of the models that have a second model for the screens that are not a battle: the count, then the numbers.
const MENU_LIST: &str = "menu.bin";
/// The species and the slot of Mega Gengar.
const MEGA_GENGAR: (usize, usize) = (94, 1);

/// The files of the models in the folder of the SD card, while [`Library::write_models`] writes them. A file that has the right bytes
/// already is not written again: most of the models stay the same when the user adds one pack.
struct ModelFolder {
    folder: std::path::PathBuf,
    /// The number and the size of each file of this write.
    sizes: std::sync::Mutex<std::collections::BTreeMap<u32, u32>>,
    /// The files of this write that have a copy without the choices of the user.
    copies: std::collections::BTreeSet<u32>,
    /// How the files of the last write were made.
    old: Marks,
    /// The source of each model of this write, by the number of its first file.
    sources: std::sync::Mutex<std::collections::BTreeMap<usize, String>>,
}

impl ModelFolder {
    /// Opens the folder. The list goes away first: a write that stops in the middle must not leave a list of other files.
    /// `maker` is what makes the models now (see [`maker`]).
    fn open(folder: &Path, maker: String) -> Result<ModelFolder, String> {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let old = std::fs::read(folder.join(MARKS_FILE)).ok().and_then(|bytes| serde_json::from_slice::<Marks>(&bytes).ok()).filter(|old| old.maker == maker && !maker.is_empty());
        for name in ["index.bin", COPIES_MARK, MARKS_FILE] {
            let path = folder.join(name);
            if path.exists() {
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        Ok(ModelFolder { folder: folder.to_path_buf(), sizes: Default::default(), copies: Default::default(), old: old.unwrap_or(Marks { maker, ..Marks::default() }), sources: Default::default() })
    }

    /// Writes the files of a model of a pack from the file number `first`. A model that is there already, from the same source, stays.
    fn write_model<'a>(&self, first: usize, pack: &'a Pack, name: &str, readers: &mut Readers<'a>, older: Option<&OlderTemplates>) -> Result<(), String> {
        let source = readers.open(pack)?.mark(name);
        if let Some(source) = &source {
            self.sources.lock().map_err(|_| "The list of the model files is lost.".to_string())?.insert(first, source.clone());
            let known = self.old.models.get(&first).filter(|known| known.source == *source && known.files.len() == MODEL_FILES);
            if let Some(known) = known {
                let is_same = known.files.iter().enumerate().all(|(file, seen)| size_and_date(&self.folder.join(format!("{}.pc", first + file))) == Some(*seen));
                if is_same {
                    let mut sizes = self.sizes.lock().map_err(|_| "The list of the model files is lost.".to_string())?;
                    sizes.extend(known.files.iter().enumerate().map(|(file, seen)| ((first + file) as u32, (seen.0 as u32).saturating_sub(4))));
                    return Ok(());
                }
            }
        }
        let files = for_game(readers.open(pack)?.read(name)?, older, name)?;
        let mut files: Vec<_> = files.iter().enumerate().map(|(file, bytes)| engine_ready(file, bytes)).collect();
        // A screen loads the model, the face, the textures (normal or shiny), the settings and one file of motions.
        let size = |file: usize| files.get(file).map_or(0, |bytes| bytes.len());
        let room = LARGEST_MODEL.saturating_sub(size(0) + size(1) + size(2).max(size(3)) + size(7));
        for file in [BATTLE_MOTION_FILE, AMIE_MOTION_FILE] {
            if let Some(lighter) = files.get(file).and_then(|bytes| gen6_modelport::motion::lighten_motions(bytes, room)) {
                files[file] = std::borrow::Cow::Owned(lighter);
            }
        }
        // The motions are not enough for a model with very big textures: these get smaller. Only X and Y have this limit.
        if older.is_some() {
            let size = |file: usize| files.get(file).map_or(0, |bytes| bytes.len());
            let room = LARGEST_MODEL.saturating_sub(size(0) + size(1) + size(BATTLE_MOTION_FILE).max(size(AMIE_MOTION_FILE)) + size(7));
            for file in TEXTURE_FILES {
                if let Some(lighter) = files.get(file).and_then(|bytes| gen6_modelport::texture::lighten_textures(bytes, room).ok()?) {
                    files[file] = std::borrow::Cow::Owned(lighter);
                }
            }
        }
        files.iter().enumerate().try_for_each(|(file, bytes)| self.write(first + file, bytes))
    }

    /// How the models of this write were made. A model that has choices of the user is not in it: it is made again each time.
    fn marks(&self) -> Marks {
        let sources = self.sources.lock().map(|sources| sources.clone()).unwrap_or_default();
        let models = sources.into_iter().filter(|(first, _)| self.copies.range(*first as u32..(first + MODEL_FILES) as u32).next().is_none()).filter_map(|(first, source)| {
            let files = (0..MODEL_FILES).map(|file| size_and_date(&self.folder.join(format!("{}.pc", first + file)))).collect::<Option<Vec<_>>>()?;
            Some((first, ModelMark { source, files }))
        });
        Marks { maker: self.old.maker.clone(), models: models.collect() }
    }

    /// Writes bytes in a file, after the bytes of `start`, when the file does not have them.
    fn put(&self, name: &str, start: &[u8], bytes: &[u8]) -> Result<(), String> {
        let path = self.folder.join(name);
        let size = (start.len() + bytes.len()) as u64;
        let is_same = std::fs::metadata(&path).is_ok_and(|data| data.len() == size) && std::fs::read(&path).is_ok_and(|old| old.starts_with(start) && &old[start.len()..] == bytes);
        if is_same {
            return Ok(());
        }
        gen6_core::write_whole(&path, [start, bytes].concat()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes a file of a model. A file that is written again (a replaced model over the model of the game) keeps one entry in the list.
    fn write(&self, id: usize, bytes: &[u8]) -> Result<(), String> {
        self.put(&format!("{id}.pc"), &(bytes.len() as u32).to_le_bytes(), bytes)?;
        self.sizes.lock().map_err(|_| "The list of the model files is lost.".to_string())?.insert(id as u32, bytes.len() as u32);
        Ok(())
    }

    /// Writes the second model of Mega Gengar, for the screens that are not a battle, and gives the number of its first file: beside
    /// `<file>.pc`, the file `<file>.menu.pc` has the same size. `list` is the list of the models. Only X and Y need it.
    fn write_menu_models(&self, list: &[u8]) -> Result<Vec<u32>, String> {
        let (species, slot) = MEGA_GENGAR;
        // Each species has the number of its first slot (2 bytes), the number of its slots and the flags.
        let Some(&[low, high, count, _]) = list.get((species - 1) * 4..species * 4) else { return Ok(Vec::new()) };
        if !gen6_core::game::Game::current().is_x_y() || usize::from(count) <= slot {
            return Ok(Vec::new());
        }
        let first = gen6_core::game::Game::model_file(usize::from(u16::from_le_bytes([low, high])) + slot);
        let (Some(model), Some(normal), Some(shiny), Some(motions)) = (self.read(first), self.read(first + 2), self.read(first + 3), self.read(first + BATTLE_MOTION_FILE)) else { return Ok(Vec::new()) };
        let Some(made) = gen6_modelport::glow::for_menus(&model, &[&normal, &shiny], &motions)? else { return Ok(Vec::new()) };
        for (file, bytes) in [0, 2, 3].into_iter().zip(&made) {
            self.put(&format!("{}.menu.pc", first + file), &(bytes.len() as u32).to_le_bytes(), bytes)?;
        }
        Ok(vec![first as u32])
    }

    /// Keeps the bytes that a file has without the choices of the user.
    fn write_copy(&mut self, id: usize, bytes: &[u8]) -> Result<(), String> {
        self.copies.insert(id as u32);
        self.put(&format!("{id}.base"), &[], bytes)
    }

    /// The bytes of a file that this write made. The other files of the folder are old.
    fn read(&self, id: usize) -> Option<Vec<u8>> {
        self.sizes.lock().ok()?.get(&(id as u32))?;
        std::fs::read(self.folder.join(format!("{id}.pc"))).ok().filter(|raw| raw.len() > 4).map(|mut raw| raw.split_off(4))
    }

    /// Removes the files of the earlier writes, then writes the list of the models (`0.raw`) and the list of the files.
    fn close(self, raw: &[u8], menus: &[u32]) -> Result<(), String> {
        let marks = serde_json::to_vec(&self.marks()).map_err(|e| format!("{MARKS_FILE}: {e}"))?;
        let sizes = self.sizes.lock().map_err(|_| "The list of the model files is lost.".to_string())?;
        for entry in std::fs::read_dir(&self.folder).map_err(|e| format!("{}: {e}", self.folder.display()))?.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_kept = match name.split_once('.') {
                Some((id, "pc")) => id.parse().is_ok_and(|id| sizes.contains_key(&id)),
                Some((id, "base")) => id.parse().is_ok_and(|id| self.copies.contains(&id)),
                Some((id, "menu.pc")) => menus.iter().any(|first| [0, 2, 3].iter().any(|file| id.parse() == Ok(first + file))),
                _ => name == "0.raw" || name == MENU_LIST,
            };
            if !is_kept && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                std::fs::remove_file(entry.path()).map_err(|e| format!("{}: {e}", entry.path().display()))?;
            }
        }
        let mut list = (sizes.len() as u32).to_le_bytes().to_vec();
        for (id, size) in sizes.iter() {
            list.extend_from_slice(&id.to_le_bytes());
            list.extend_from_slice(&size.to_le_bytes());
        }
        self.put("0.raw", &[], raw)?;
        let menus: Vec<u8> = std::iter::once(menus.len() as u32).chain(menus.iter().copied()).flat_map(u32::to_le_bytes).collect();
        self.put(MENU_LIST, &[], &menus)?;
        self.put("index.bin", &[], &list)?;
        self.put(MARKS_FILE, &[], &marks)?;
        gen6_core::write_whole(self.folder.join(COPIES_MARK), []).map_err(|e| format!("{COPIES_MARK}: {e}"))
    }
}

/// The packs that are open while the models are written.
#[derive(Default)]
struct Readers<'a>(std::collections::HashMap<&'a str, crate::pack::ModelReader<'a>>);

impl<'a> Readers<'a> {
    fn open(&mut self, pack: &'a Pack) -> Result<&mut crate::pack::ModelReader<'a>, String> {
        Ok(match self.0.entry(pack.id.as_str()) {
            std::collections::hash_map::Entry::Occupied(found) => found.into_mut(),
            std::collections::hash_map::Entry::Vacant(place) => place.insert(pack.model_reader()?),
        })
    }
}

/// The `model_form` of the model that has this place in the list of the models of the registry: the carrier and the form of
/// the carrier, as the plugin reads them (1 to 254 for the first carrier, 257 to 510 for the second).
pub fn carrier_form(index: usize) -> u16 {
    ((index / MODELS_PER_CARRIER) * 256 + index % MODELS_PER_CARRIER + 1) as u16
}

/// The id of the pack of the icons of Pokémon HOME.
const HOME_ICON_PACK: &str = "home-icons";
/// The pack that holds the replacements of the models of the species of the game.
pub const REPLACEMENT_PACK: &str = "studio-models";

/// The ending of the name of an imported model: the model `x` that the pack shipped is replaced by `x+import`.
pub const IMPORTED_SUFFIX: &str = "+import";

/// The ending of the name of a model that the user made for a form that had none (a new form): taking the model away gives the form back the
/// model that the game shows for it.
pub const USER_SUFFIX: &str = "+new";

/// A file of the model archive as the plugin serves it from the SD card: not compressed (the plugin compresses it again for the game, so a
/// file that is copied compressed would reach the game compressed two times).
fn game_file(archive: &Garc, id: usize) -> Option<Vec<u8>> {
    archive.first_file_decompressed(id)
}

/// The texts of a new species in each language: its name, and a category and a Pokédex entry that the user can change.
fn first_texts(name: &str) -> crate::pack::SpeciesExtras {
    const TEXTS: [(&str, &str, &str); 8] = [
        ("ja", "しんしゅ", "みつかった ばかりの ポケモン。"),
        ("ja_kanji", "新種", "見つかった ばかりの ポケモン。"),
        ("en", "New", "A Pokémon that was found only recently."),
        ("fr", "Inédit", "Un Pokémon découvert depuis peu."),
        ("it", "Nuovo", "Un Pokémon scoperto da poco."),
        ("de", "Neuling", "Ein Pokémon, das erst vor Kurzem entdeckt wurde."),
        ("es", "Nuevo", "Un Pokémon descubierto hace poco."),
        ("ko", "신종", "발견된 지 얼마 안 된 포켓몬."),
    ];
    let field = |pick: &dyn Fn(&(&str, &str, &str)) -> String| TEXTS.iter().map(|texts| (texts.0.to_string(), pick(texts))).collect();
    let mut texts = std::collections::BTreeMap::new();
    texts.insert("name".to_string(), field(&|_| name.to_string()));
    texts.insert("category".to_string(), field(&|texts| texts.1.to_string()));
    texts.insert("entry".to_string(), field(&|texts| texts.2.to_string()));
    crate::pack::SpeciesExtras { texts, ..Default::default() }
}

fn pack_path(id: &str) -> String {
    format!("{FOLDER}/packs/{id}.gen6pack")
}

/// A pack that is installed (or was installed).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPack {
    pub id: String,
    pub name: String,
    pub version: String,
    /// False for a pack that was removed: its places stay reserved.
    pub active: bool,
    /// The things of the pack that the user turned off, by key (for example `icon:0003-Mega`, see `PackIcon::key`).
    /// Studio does not write them on the SD card.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled: Vec<String>,
}

/// The first file number for the icons of the species of the packs. The archive of the icons of the game has fewer files.
pub const FIRST_PACK_ICON: u16 = 5000;

/// The first file number for the icons of the forms that the packs add.
pub const FIRST_FORM_ICON: u16 = 7000;

/// The path on the SD card of the table that gives the plugin the icon file of each species and form of the packs.
///
/// Little-endian: the signature `SICM`, a `u32` count, then for each entry three `u16`: the species number, the form and the file.
pub const ICON_MAP_PATH: &str = "species/icon_map.bin";

/// The number of the first species of a pack.
const FIRST_PACK_SPECIES: u16 = FIRST_SPECIES;
/// The file of the cry of the first species of the packs (the same number as `gen6_cry::FIRST_NEW_SPECIES_FILE`).
const FIRST_CRY_FILE: u32 = 5000;
/// The file of the Pokédex picture of the first species of the packs, and the distance to the picture with the other colors (the
/// same numbers as `FIRST_PACK_PICTURE` and `SHINY_OFFSET` of the species module).
const FIRST_PICTURE_FILE: u32 = 2100;
const PICTURE_SHINY_OFFSET: u32 = 1008;
/// The first file of the Pokédex pictures of the forms that a pack adds: the place of the form in the registry is added to it.
pub const FIRST_FORM_PICTURE: u32 = 4000;

/// The list of the icon files that the packs wrote, on the computer.
const ICON_STATE_PATH: &str = "species/icon_state.json";

/// Writes an icon file on the SD card when it is not there yet.
fn write_icon(sd: &SdCard, file: u16, bytes: &[u8]) -> Result<(), String> {
    let path = format!("species/icon/{file}.bin");
    if sd.read(&path).as_deref() != Some(bytes) {
        sd.write(&path, bytes)?;
        sd.mark_changed(&path)?;
    }
    Ok(())
}

/// Removes an icon file of the SD card: the game shows its own picture again.
fn remove_icon(sd: &SdCard, file: u16) -> Result<(), String> {
    let path = format!("species/icon/{file}.bin");
    if sd.remove(&path)? {
        sd.mark_changed(&path)?;
    }
    Ok(())
}

/// Writes the table of the icons (see [`ICON_MAP_PATH`]) when it changed.
fn write_icon_map(sd: &SdCard, map: &[(u16, u16, u16)]) -> Result<(), String> {
    let mut table = b"SICM".to_vec();
    table.extend_from_slice(&(map.len() as u32).to_le_bytes());
    for (species, form, file) in map {
        for value in [species, form, file] {
            table.extend_from_slice(&value.to_le_bytes());
        }
    }
    if sd.read(ICON_MAP_PATH).as_deref() != Some(table.as_slice()) {
        sd.write(ICON_MAP_PATH, &table)?;
        sd.mark_changed(ICON_MAP_PATH)?;
    }
    Ok(())
}

/// An icon file of a Pokémon: a picture of 40 × 30 pixels as a CLIM compressed with LZ11. A partial transparency stays (see
/// [`gen6_core::Clim::from_rgba_icon`]).
pub fn icon_file_bytes(png: &[u8]) -> Result<Vec<u8>, String> {
    let image = image::load_from_memory(png).map_err(|e| format!("icon: {e}"))?.to_rgba8();
    if image.width() != 40 || image.height() != 30 {
        return Err(format!("An icon must have 40 × 30 pixels, this one has {} × {}.", image.width(), image.height()));
    }
    let clim = gen6_core::Clim::from_rgba_icon(40, 30, image.as_raw())?;
    Ok(gen6_core::lz::compress_lz11(&clim.to_bytes()))
}

/// An item icon file of the game: a picture of 30 × 30 pixels as a CLIM compressed with LZ11 (as the Item page writes it).
pub fn item_icon_file_bytes(png: &[u8]) -> Result<Vec<u8>, String> {
    let image = image::load_from_memory(png).map_err(|e| format!("item icon: {e}"))?.to_rgba8();
    let side = gen6_core::item_icons::SIZE as u32;
    if image.width() != side || image.height() != side {
        return Err(format!("An item icon must have {side} × {side} pixels, this one has {} × {}.", image.width(), image.height()));
    }
    let clim = gen6_core::Clim::from_rgba_icon(side as usize, side as usize, image.as_raw())?;
    Ok(gen6_core::lz::compress_lz11(&clim.to_bytes()))
}

/// The place of a species: its number is `FIRST_SPECIES` and its position in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredSpecies {
    pub name: String,
    pub pack: String,
}

/// The place of a form, in the order that the plugin adds the forms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredForm {
    pub species: Ref,
    pub form: u16,
    pub pack: String,
    /// The slots that the form owns at the end of the list of the models of its species of the game: 0 for the other forms, 1 or
    /// 2 for a form that has its own model(s). The slots stay reserved when the pack is removed.
    #[serde(default)]
    pub slots: u8,
}

/// The place of a model of a pack: its position in the list gives its place in the model slots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredModel {
    pub name: String,
    pub pack: String,
}

/// A model of a species of the game whose waiting motions keep the glow of the attacks on (see `gen6_core::glow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlowChoice {
    pub species: u16,
    /// The model of the species (0 is the normal one), or -1 for all its models.
    pub slot: i16,
}

/// The changes of the settings file of a model of a species of the game: its numbers (height, camera...) and the color changes of
/// the shiny Pokémon (see `gen6_core::model_settings`). A `None` keeps what the game has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelEdit {
    pub species: u16,
    /// The model of the species (0 is the normal one).
    pub slot: u8,
    pub numbers: Option<gen6_core::model_settings::ModelNumbers>,
    pub colors: Option<Vec<gen6_core::model_settings::ColorChange>>,
    /// The colors of the model itself (the flames, the gas): the material, the number of its constant color and the new color.
    #[serde(default)]
    pub base_colors: Option<Vec<BaseColor>>,
    /// The shadow of the body: where it starts and how soft its edge is.
    #[serde(default)]
    pub shadow: Option<gen6_core::shading::Shadow>,
}

/// A constant color of a material of a model that the user set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseColor {
    pub material: String,
    pub constant: u8,
    pub rgb: [u8; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    pub packs: Vec<InstalledPack>,
    pub species: Vec<RegisteredSpecies>,
    pub forms: Vec<RegisteredForm>,
    #[serde(default)]
    pub models: Vec<RegisteredModel>,
    #[serde(default)]
    pub idle_glow: Vec<GlowChoice>,
    #[serde(default)]
    pub model_edits: Vec<ModelEdit>,
    /// The pictures of the models of the game that the user painted again.
    #[serde(default)]
    pub model_pictures: Vec<ModelPicture>,
}

/// A picture of a model of a species of the game that the user painted again. Its pixels (RGBA, the first row at the top) are
/// in the file [`ModelPicture::path`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPicture {
    pub species: u16,
    /// The model of the species (0 is the normal one).
    pub slot: u8,
    /// True for the picture of the shiny Pokémon.
    pub shiny: bool,
    /// The name of the picture in the file of the game.
    pub name: String,
}

impl ModelPicture {
    pub fn path(&self) -> String {
        format!("species/model_picture/{}_{}/{}{}.rgba", self.species, self.slot, self.name, if self.shiny { "_shiny" } else { "" })
    }
}

/// The painted pictures of a registry, with their pixels.
fn pictures_of(registry: &Registry, sd: &SdCard) -> Vec<(ModelPicture, Vec<u8>)> {
    registry.model_pictures.iter().filter_map(|picture| Some((picture.clone(), sd.read(&picture.path())?))).collect()
}

/// The registry and the packs that it names.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub registry: Registry,
    /// The packs, whether active or not (the data of a removed pack is kept until the user deletes it for good).
    pub packs: Vec<Pack>,
    /// The pixels of the painted pictures of the registry.
    pictures: Vec<(ModelPicture, Vec<u8>)>,
}

impl Library {
    /// Reads the registry and the packs from the SD card. An empty library when nothing is installed.
    pub fn open(sd: &SdCard) -> Result<Library, String> {
        let Some(bytes) = sd.read(REGISTRY_PATH) else { return Ok(Library::default()) };
        // The older versions named the files `.sangopack`.
        for old in sd.files_in(&format!("{FOLDER}/packs")).into_iter().filter(|name| name.ends_with(".sangopack")) {
            let new = format!("{}.gen6pack", old.trim_end_matches(".sangopack"));
            if let Some(content) = sd.read(&old) {
                if sd.read(&new).is_none() {
                    sd.write(&new, &content)?;
                }
                let _ = sd.remove(&old);
            }
        }
        let registry: Registry = serde_json::from_slice(&bytes).map_err(|e| format!("{REGISTRY_PATH}: {e}"))?;
        let mut packs = Vec::new();
        for installed in &registry.packs {
            let path = sd.path(&pack_path(&installed.id))?;
            if !path.is_file() {
                return Err(format!("The pack '{}' is in the registry but its file is missing.", installed.id));
            }
            packs.push(Pack::open(&path).map_err(|e| format!("{}: {e}", installed.id))?.for_this_game());
        }
        let pictures = pictures_of(&registry, sd);
        Ok(Library { registry, packs, pictures })
    }

    /// [`Library::open_choices`] with the pictures that the user painted.
    pub fn open_pictures(sd: &SdCard) -> Result<Library, String> {
        let library = Library::open_choices(sd)?;
        let pictures = pictures_of(&library.registry, sd);
        Ok(Library { pictures, ..library })
    }

    /// The choices of the user without the packs and the painted pictures: what a page needs to show its check boxes. The
    /// packs are big and take time to open.
    pub fn open_choices(sd: &SdCard) -> Result<Library, String> {
        let Some(bytes) = sd.read(REGISTRY_PATH) else { return Ok(Library::default()) };
        let registry: Registry = serde_json::from_slice(&bytes).map_err(|e| format!("{REGISTRY_PATH}: {e}"))?;
        Ok(Library { registry, ..Library::default() })
    }

    /// The number of a species of a pack, by its name.
    pub fn number_of(&self, name: &str) -> Option<u16> {
        self.registry.species.iter().position(|s| s.name == name).map(|place| FIRST_SPECIES + place as u16)
    }

    fn resolve(&self, reference: &Ref) -> Option<u16> {
        match reference {
            Ref::Game(number) => Some(*number),
            Ref::Key(name) => self.number_of(name),
        }
    }

    /// The forms of the registry in the order that the game needs: the forms of a species follow their numbers, because the game finds
    /// the data and the model of a form by its place. A pack that comes later can have a smaller number (Mega Slowbro after Galarian
    /// Slowbro). The places of the registry do not change: the files of the icons use them.
    fn forms_in_order(&self) -> Vec<&RegisteredForm> {
        let mut forms: Vec<&RegisteredForm> = self.registry.forms.iter().collect();
        let mut done: Vec<&Ref> = Vec::new();
        for start in 0..forms.len() {
            let species = &self.registry.forms[start].species;
            if done.contains(&species) {
                continue;
            }
            done.push(species);
            let places: Vec<usize> = (start..forms.len()).filter(|&place| forms[place].species == *species).collect();
            let mut sorted: Vec<&RegisteredForm> = places.iter().map(|&place| forms[place]).collect();
            sorted.sort_by_key(|form| form.form);
            for (place, form) in places.into_iter().zip(sorted) {
                forms[place] = form;
            }
        }
        forms
    }

    /// The names of the forms of the active packs that have one: `(species, form, name)`.
    pub fn form_names(&self) -> Vec<(u16, u16, String)> {
        let mut names = Vec::new();
        for pack in self.packs.iter().filter(|pack| self.is_active(&pack.id)) {
            for form in pack.forms.iter().filter(|form| !form.name.trim().is_empty()) {
                let species = match &form.species {
                    Ref::Game(number) => Some(*number),
                    Ref::Key(key) => self.number_of(key),
                };
                if let Some(species) = species {
                    names.push((species, form.form, form.name.trim().to_string()));
                }
            }
        }
        names
    }

    fn is_active(&self, pack_id: &str) -> bool {
        self.registry.packs.iter().any(|p| p.id == pack_id && p.active)
    }

    /// Installs a pack: gives numbers to its species and its forms. The numbers of a pack that was installed before come back,
    /// and a pack that is installed again (a new version of it) keeps its numbers and replaces its data.
    /// Nothing changes when the pack is refused.
    pub fn install(&mut self, pack: Pack) -> Result<(), String> {
        pack.check()?;
        if pack.games == Some(crate::pack::PackGames::Xy) && !gen6_core::game::Game::current().is_x_y() {
            return Err(format!("The pack '{}' is for X and Y: this game has its content already.", pack.id));
        }
        if let Some(owner) = self.packs.iter().find(|p| self.is_active(&p.id) && p.id != pack.id && p.replaces.contains(&pack.id)) {
            return Err(format!("The pack '{}' has the content of the pack '{}' already.", owner.id, pack.id));
        }
        for name in pack.needed_names() {
            if self.registry.species.iter().all(|s| s.name != name || !self.is_active(&s.pack)) {
                return Err(format!("The pack '{}' needs the species '{name}': install the pack that has it first.", pack.id));
            }
        }
        let pack = pack.for_this_game();
        let mut registry = self.registry.clone();
        // The packs whose content is in this one go away: their species and forms belong to this pack now, with the same numbers.
        for old in registry.packs.iter_mut().filter(|p| pack.replaces.contains(&p.id)) {
            old.active = false;
        }
        for species in &pack.species {
            match registry.species.iter().position(|s| s.name == species.name) {
                Some(place) if registry.species[place].pack == pack.id => {}
                Some(place) => {
                    // A species that a pack gave up (the pack was cut in two): the pack that installed it first no longer has it,
                    // so the new pack takes it over with the same number and the same model slot.
                    let old = registry.species[place].pack.clone();
                    if !pack.replaces.contains(&old) && self.is_active(&old) && self.packs.iter().any(|p| p.id == old && p.species.iter().any(|s| s.name == species.name)) {
                        return Err(format!(
                            "The species '{}' is already installed by the pack '{old}'. If it moved to '{}', install the new version of '{old}' first, or both together.",
                            species.name, pack.id
                        ));
                    }
                    registry.species[place].pack = pack.id.clone();
                    if let ModelRef::File { file } = &species.model {
                        if let Some(model) = registry.models.iter_mut().find(|m| m.pack == old && &m.name == file) {
                            model.pack = pack.id.clone();
                        }
                    }
                }
                None => registry.species.push(RegisteredSpecies { name: species.name.clone(), pack: pack.id.clone() }),
            }
        }
        for form in &pack.forms {
            let slots = if Pack::extends_game_species(form) { 1 + u8::from(form.female_model.is_some()) } else { 0 };
            // The form of a pack that is not installed any more is taken over too: a species has one place for each form.
            let gone = |id: &str| registry.packs.iter().all(|p| p.id != id || !p.active);
            let free: Vec<String> = registry.forms.iter().filter(|f| gone(&f.pack)).map(|f| f.pack.clone()).collect();
            let own = |f: &&mut RegisteredForm| f.species == form.species && f.form == form.form && (f.pack == pack.id || free.contains(&f.pack));
            match registry.forms.iter_mut().find(own) {
                Some(known) => {
                    known.slots = slots;
                    known.pack = pack.id.clone();
                }
                None => registry.forms.push(RegisteredForm { species: form.species.clone(), form: form.form, pack: pack.id.clone(), slots }),
            }
        }
        for name in pack.carrier_model_names() {
            if !registry.models.iter().any(|m| m.pack == pack.id && m.name == name) {
                registry.models.push(RegisteredModel { name, pack: pack.id.clone() });
            }
        }
        if registry.species.len() > MAX_SPECIES || registry.forms.len() > MAX_FORMS || registry.models.len() > MAX_MODELS {
            return Err(format!("The plugin holds {MAX_SPECIES} species, {MAX_FORMS} forms and {MAX_MODELS} models at most: this pack does not fit."));
        }
        match registry.packs.iter_mut().find(|p| p.id == pack.id) {
            Some(found) => {
                found.active = true;
                found.name = pack.name.clone();
                found.version = pack.version.clone();
            }
            None => registry.packs.push(InstalledPack { id: pack.id.clone(), name: pack.name.clone(), version: pack.version.clone(), active: true, disabled: Vec::new() }),
        }
        self.packs.retain(|p| p.id != pack.id);
        self.packs.push(pack);
        self.registry = registry;
        Ok(())
    }

    /// Installs several packs. A pack that needs a species of another pack waits until that pack is installed, so the order of
    /// the list does not matter for the dependencies (the order of the others is kept: it gives the numbers). Returns the
    /// result for each pack, in the order in which the packs were tried.
    pub fn install_many(&mut self, packs: Vec<Pack>) -> Vec<(String, Result<(), String>)> {
        let mut results = Vec::new();
        // The packs that are installed already come first: a new version that gave species up lets the other packs take them over.
        let (mut waiting, others): (Vec<Pack>, Vec<Pack>) = packs.into_iter().partition(|p| self.registry.packs.iter().any(|i| i.id == p.id));
        waiting.extend(others);
        while !waiting.is_empty() {
            let before = waiting.len();
            let mut later = Vec::new();
            let mut last_error = String::new();
            for pack in waiting {
                match self.install(pack.clone()) {
                    Ok(()) => results.push((pack.id.clone(), Ok(()))),
                    Err(error) if error.contains("needs the species") || error.contains("is already installed by the pack") => {
                        last_error = error;
                        later.push(pack);
                    }
                    Err(error) => results.push((pack.id.clone(), Err(error))),
                }
            }
            if later.len() == before {
                for pack in later {
                    results.push((pack.id.clone(), Err(last_error.clone())));
                }
                break;
            }
            waiting = later;
        }
        results
    }

    /// Removes a pack. Its places in the registry stay reserved.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        match self.registry.packs.iter_mut().find(|p| p.id == id && p.active) {
            Some(found) => {
                found.active = false;
                Ok(())
            }
            None => Err(format!("The pack '{id}' is not installed.")),
        }
    }

    /// Replaces the model of a species of a pack (`form` 0) or of a form of a pack by an imported model, or puts the model that the pack
    /// shipped back (`imported` is None). The pack file on the SD card is written again, with the original model kept in it.
    ///
    /// A species or a form that shows a model of the game (a new species, for example) gets a model of its own the same way, and
    /// shows the model of the game again when the imported model is taken away.
    ///
    /// The 8 files of the imported model are the ones that the importer makes. Nothing changes when this returns an error.
    pub fn set_model(&mut self, sd: &SdCard, species: &Ref, form: u16, imported: Option<Vec<Vec<u8>>>) -> Result<(), String> {
        if let Some(files) = &imported {
            if files.len() != MODEL_FILES {
                return Err(format!("A model has {MODEL_FILES} files, not {}.", files.len()));
            }
        }
        let place = self
            .packs
            .iter()
            .position(|pack| {
                self.is_active(&pack.id)
                    && match (species, form) {
                        (Ref::Key(name), 0) => pack.species.iter().any(|s| s.name == *name),
                        _ => pack.forms.iter().any(|f| f.species == *species && f.form == form),
                    }
            })
            .ok_or("No installed pack owns this model.")?;
        let old = self.packs[place].clone();
        let mut pack = old.clone();
        let current = match (species, form) {
            (Ref::Key(name), 0) => pack.species.iter_mut().find(|s| s.name == *name).map(|s| &mut s.model),
            _ => pack.forms.iter_mut().find(|f| f.species == *species && f.form == form).and_then(|f| f.model.as_mut()),
        };
        let Some(model) = current else { return Err("This form has no model of its own.".into()) };
        if let ModelRef::Native { native } = *model {
            // The first model of its own: the model of the game is noted, so that it can come back.
            let Some(files) = imported else { return Err("There is no imported model here: this is already a model of the game.".into()) };
            let number = match species {
                Ref::Game(number) => *number,
                Ref::Key(name) => self.number_of(name).ok_or_else(|| format!("The species '{name}' has no number."))?,
            };
            let file = format!("pm{number:04}_{form:02}{USER_SUFFIX}");
            *model = ModelRef::File { file: file.clone() };
            pack.borrowed_models.insert(file.clone(), native);
            return self.store_user_pack(sd, Some(&old), pack, Some((file, files)));
        }
        let ModelRef::File { file } = model else { return Err("This model cannot be replaced.".into()) };
        if let Some(&native) = pack.borrowed_models.get(file.as_str()) {
            let new_files = match imported {
                Some(files) => Some((file.clone(), files)),
                None => {
                    *model = ModelRef::Native { native };
                    None
                }
            };
            return self.store_user_pack(sd, Some(&old), pack, new_files);
        }
        let base = file.strip_suffix(IMPORTED_SUFFIX).unwrap_or(file).to_string();
        let replaced = format!("{base}{IMPORTED_SUFFIX}");
        let mut new_files: Option<(String, Vec<Vec<u8>>)> = None;
        match imported {
            Some(files) => {
                if replaced.chars().count() > 60 {
                    return Err(format!("The name of the model '{base}' is too long to be replaced."));
                }
                *file = replaced.clone();
                new_files = Some((replaced.clone(), files));
            }
            None => {
                if *file == base {
                    return Err("This is already the model of the pack.".into());
                }
                *file = base.clone();
            }
        }
        // The original stays in the file of the pack while no species and no form use it.
        pack.kept_models.retain(|name| *name != replaced);
        if !pack.model_refs().iter().any(|m| matches!(m, ModelRef::File { file } if *file == base)) && !pack.kept_models.contains(&base) {
            pack.kept_models.push(base);
        }
        self.store_user_pack(sd, Some(&old), pack, new_files)
    }

    /// Gives a form of a pack its own model, or takes it away (`imported` is None). It is for the forms that have no model of the pack yet, like
    /// a new form: the form then shows its own model and the other forms of the species keep theirs. `name` is the name of the new model.
    /// A form that has a model of its pack is handled like in [`Library::set_model`].
    pub fn set_form_model(&mut self, sd: &SdCard, species: &Ref, form: u16, imported: Option<Vec<Vec<u8>>>, name: &str) -> Result<(), String> {
        if let Some(files) = &imported {
            if files.len() != MODEL_FILES {
                return Err(format!("A model has {MODEL_FILES} files, not {}.", files.len()));
            }
        }
        // The model of a species of a pack (form 0) is not the model of a form.
        let Some(place) = self.packs.iter().position(|pack| self.is_active(&pack.id) && pack.forms.iter().any(|f| f.species == *species && f.form == form)) else {
            return self.set_model(sd, species, form, imported);
        };
        let old = self.packs[place].clone();
        let mut pack = old.clone();
        let Some(entry) = pack.forms.iter_mut().find(|f| f.species == *species && f.form == form) else { return Err("No installed pack owns this form.".into()) };
        let own = match &entry.model {
            None => None,
            Some(ModelRef::File { file }) if file.ends_with(USER_SUFFIX) => Some(file.clone()),
            Some(_) => return self.set_model(sd, species, form, imported),
        };
        let new_model = match (imported, own) {
            (Some(files), Some(file)) => Some((file, files)),
            (Some(files), None) => {
                let file = format!("{name}{USER_SUFFIX}");
                if file.chars().count() > 60 {
                    return Err(format!("The name of the model '{name}' is too long."));
                }
                entry.model = Some(ModelRef::File { file: file.clone() });
                Some((file, files))
            }
            (None, Some(file)) => {
                // The form shows what it showed before: a model of the game that it named, or the model that the game has for it.
                entry.model = pack.borrowed_models.get(&file).map(|&native| ModelRef::Native { native });
                None
            }
            (None, None) => return Err("This form has no model of its own.".into()),
        };
        self.store_user_pack(sd, Some(&old), pack, new_model)
    }

    /// Replaces a model of a species of the game (slot 0 is the normal model) by an imported one, or puts the model of the game
    /// back (`imported` is None). The replacements are kept in a pack of their own, `studio-models`, that this creates.
    pub fn replace_game_model(&mut self, sd: &SdCard, species: u16, slot: u8, imported: Option<Vec<Vec<u8>>>) -> Result<(), String> {
        if !(1..=721).contains(&species) || CARRIERS.contains(&species) {
            return Err(format!("The model of the species {species} cannot be replaced: Studio uses its model slots for the models of the packs."));
        }
        if let Some(files) = &imported {
            if files.len() != MODEL_FILES {
                return Err(format!("A model has {MODEL_FILES} files, not {}.", files.len()));
            }
        }
        let old = self.packs.iter().find(|p| p.id == REPLACEMENT_PACK).cloned();
        let mut pack = old.clone().unwrap_or_else(|| Pack { id: REPLACEMENT_PACK.into(), name: "My models".into(), version: "1".into(), ..Pack::default() });
        let name = format!("species-{species:04}-slot-{slot:02}");
        pack.replacements.retain(|r| !(r.species == species && r.slot == slot));
        let mut new_files = None;
        match imported {
            Some(files) => {
                pack.replacements.push(ModelReplacement { species, slot, model: name.clone() });
                new_files = Some((name, files));
            }
            None if old.as_ref().is_none_or(|p| !p.replacements.iter().any(|r| r.species == species && r.slot == slot)) => {
                return Err("This is already the model of the game.".into());
            }
            None => {}
        }
        self.store_user_pack(sd, old.as_ref(), pack, new_files)
    }

    /// Adds a form to a species of the game or of a pack, with the data `data` (80 bytes), the number `form` and the name `name` for the
    /// menus (can be empty). The form is kept in the pack of the user, `studio-models`, that this creates. The form shows the model that
    /// the game has for it until the user imports one.
    pub fn add_form(&mut self, sd: &SdCard, species: Ref, form: u16, name: &str, data: &[u8], mega: crate::table::MegaCondition) -> Result<(), String> {
        mega.check()?;
        if data.len() != crate::pack::DATA_SIZE {
            return Err(format!("The data of a form has {} bytes, not {}.", data.len(), crate::pack::DATA_SIZE));
        }
        let old = self.packs.iter().find(|p| p.id == REPLACEMENT_PACK).cloned();
        let mut pack = old.clone().unwrap_or_else(|| Pack { id: REPLACEMENT_PACK.into(), name: "My models".into(), version: "1".into(), ..Pack::default() });
        if pack.forms.iter().any(|f| f.species == species && f.form == form) {
            return Err(format!("The form {form} is already one of your forms."));
        }
        pack.forms.push(PackForm { species, form, name: name.trim().to_string(), model: None, female_model: None, data: crate::pack::to_hex(data), mega: Some(mega), gender: None, moves: Vec::new(), games: None, retired: false });
        self.store_user_pack(sd, old.as_ref(), pack, None)
    }

    /// Adds the form of a species for one gender (see [`PackForm::gender`]): the data of the Pokémon of that gender. The name of the form is the
    /// word of the gender. Fails when the species already has a form for this gender.
    pub fn add_gender_form(&mut self, sd: &SdCard, species: Ref, form: u16, gender: crate::pack::Gender, data: &[u8]) -> Result<(), String> {
        if self.packs.iter().filter(|p| self.is_active(&p.id)).flat_map(|p| p.forms.iter()).any(|f| f.species == species && f.gender == Some(gender)) {
            return Err(format!("The species already has a form for the gender {}.", gender.label()));
        }
        self.add_form(sd, species.clone(), form, gender.label(), data, crate::table::MegaCondition::Never)?;
        let old = self.packs.iter().find(|p| p.id == REPLACEMENT_PACK).cloned().ok_or("The pack of the user is missing.")?;
        let mut pack = old.clone();
        if let Some(made) = pack.forms.iter_mut().find(|f| f.species == species && f.form == form) {
            made.gender = Some(gender);
        }
        self.store_user_pack(sd, Some(&old), pack, None)
    }

    /// The forms of the active packs that are not offered any more (see [`PackForm::retired`]): `(species, form)`.
    pub fn retired_forms(&self) -> Vec<(u16, u16)> {
        let packs = self.packs.iter().filter(|pack| self.is_active(&pack.id));
        packs.flat_map(|pack| &pack.forms).filter(|form| form.retired).filter_map(|form| Some((self.resolve(&form.species)?, form.form))).collect()
    }

    /// The gender of the forms of the active packs that are bound to one: `(species, form, gender)`.
    pub fn form_genders(&self) -> Vec<(u16, u16, crate::pack::Gender)> {
        let mut genders = Vec::new();
        for pack in self.packs.iter().filter(|pack| self.is_active(&pack.id)) {
            for form in pack.forms.iter() {
                let Some(gender) = form.gender else { continue };
                let species = match &form.species {
                    Ref::Game(number) => Some(*number),
                    Ref::Key(key) => self.number_of(key),
                };
                if let Some(species) = species {
                    genders.push((species, form.form, gender));
                }
            }
        }
        genders
    }

    /// Adds a species of its own (a number from 724 on), with its name, its data (80 bytes) and the model of a species of the game
    /// until the user imports one. It goes in the pack of the user, `studio-models`. Gives the number of the new species.
    pub fn add_species(&mut self, sd: &SdCard, name: &str, data: &[u8], native_model: u16) -> Result<u16, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("The new species needs a name.".into());
        }
        if data.len() != crate::pack::DATA_SIZE {
            return Err(format!("The data of a species has {} bytes, not {}.", data.len(), crate::pack::DATA_SIZE));
        }
        if self.registry.species.iter().any(|s| s.name == name) {
            return Err(format!("A species is already named '{name}'."));
        }
        let old = self.packs.iter().find(|p| p.id == REPLACEMENT_PACK).cloned();
        let mut pack = old.clone().unwrap_or_else(|| Pack { id: REPLACEMENT_PACK.into(), name: "My models".into(), version: "1".into(), ..Pack::default() });
        pack.species.push(crate::pack::PackSpecies { name: name.to_string(), model: ModelRef::Native { native: native_model }, data: crate::pack::to_hex(data), moves: Vec::new(), evolutions: Vec::new() });
        pack.extras.insert(name.to_string(), first_texts(name));
        self.store_user_pack(sd, old.as_ref(), pack, None)?;
        self.number_of(name).ok_or_else(|| format!("The species '{name}' has no number."))
    }

    /// Removes a species that the user made (see [`Library::add_species`]) and its forms. Its number stays taken, with an empty
    /// entry in the table, so that the numbers of the other species do not move.
    pub fn remove_species(&mut self, sd: &SdCard, name: &str) -> Result<(), String> {
        let old = self
            .packs
            .iter()
            .find(|p| p.id == REPLACEMENT_PACK && p.species.iter().any(|s| s.name == name))
            .cloned()
            .ok_or("Only a species made in Gen6 Studio can be deleted here: remove the pack that has it on the Pack page.")?;
        let mut pack = old.clone();
        pack.species.retain(|s| s.name != name);
        pack.extras.remove(name);
        pack.forms.retain(|f| f.species != Ref::key(name));
        pack.icons.retain(|i| i.species != Ref::key(name));
        pack.icon_files.retain(|file, _| pack.icons.iter().any(|i| i.file == *file));
        self.store_user_pack(sd, Some(&old), pack, None)
    }

    /// Gives a species of a pack the icon of the user (a PNG file of 40 × 30 pixels), or takes it away (`png` is None): the species
    /// then shows the icon of a pack again, when a pack has one. The icon is kept in the pack of the user, `studio-models`, that this
    /// creates. Call [`Library::write_species_icon`] to write the change on the SD card.
    pub fn set_species_icon(&mut self, sd: &SdCard, name: &str, png: Option<Vec<u8>>) -> Result<(), String> {
        let number = self.number_of(name).ok_or_else(|| format!("The species '{name}' has no number."))?;
        self.set_icon(sd, Ref::key(name), 0, format!("species-{number:04}"), name, png)
    }

    /// Gives a form that a pack adds an icon of its own (`png`, 40 × 30 pixels), or takes it away (None). Call
    /// [`Library::write_form_icon`] to write the change on the SD card.
    pub fn set_form_icon(&mut self, sd: &SdCard, species: &Ref, form: u16, png: Option<Vec<u8>>) -> Result<(), String> {
        let number = self.resolve(species).ok_or("The species of the form has no number.")?;
        if form == 0 || self.form_icon_file(species, form).is_none() {
            return Err(format!("The form {form} is not a form that a pack adds."));
        }
        self.set_icon(sd, species.clone(), form, format!("form-{number:04}-{form:02}"), &format!("Form {form}"), png)
    }

    /// The file of the icons of a form that a pack adds: each one has its own number.
    pub fn form_icon_file(&self, species: &Ref, form: u16) -> Option<u16> {
        if form == 0 {
            return None;
        }
        self.registry.forms.iter().position(|f| f.species == *species && f.form == form).map(|place| FIRST_FORM_ICON + place as u16)
    }

    fn set_icon(&mut self, sd: &SdCard, key: Ref, form: u16, file: String, label: &str, png: Option<Vec<u8>>) -> Result<(), String> {
        if let Some(png) = &png {
            icon_file_bytes(png)?;
        }
        let old = self.packs.iter().find(|p| p.id == REPLACEMENT_PACK).cloned();
        let mut pack = old.clone().unwrap_or_else(|| Pack { id: REPLACEMENT_PACK.into(), name: "My models".into(), version: "1".into(), ..Pack::default() });
        let had = pack.icons.iter().any(|i| i.species == key && i.form == form);
        if png.is_none() && !had {
            return Ok(());
        }
        pack.icons.retain(|i| !(i.species == key && i.form == form));
        pack.icon_files.remove(&file);
        let icon = crate::pack::PackIcon { species: key, form, file: file.clone(), game_file: None, label: label.to_string() };
        let enabled = icon.key();
        if let Some(png) = png {
            pack.icon_files.insert(file, png);
            pack.icons.push(icon);
        }
        self.store_user_pack(sd, old.as_ref(), pack, None)?;
        self.set_enabled(REPLACEMENT_PACK, &enabled, true);
        Ok(())
    }

    /// Sets what lets a Pokémon of the species change into its form `form` of a pack in a battle. The pack that owns the form is written
    /// again.
    pub fn set_mega(&mut self, sd: &SdCard, species: &Ref, form: u16, mega: crate::table::MegaCondition) -> Result<(), String> {
        mega.check()?;
        let place = self
            .packs
            .iter()
            .position(|pack| self.is_active(&pack.id) && pack.forms.iter().any(|f| f.species == *species && f.form == form))
            .ok_or("No installed pack owns this form.")?;
        let old = self.packs[place].clone();
        let mut pack = old.clone();
        if let Some(found) = pack.forms.iter_mut().find(|f| f.species == *species && f.form == form) {
            found.mega = Some(mega);
        }
        self.store_user_pack(sd, Some(&old), pack, None)
    }

    /// Removes a form of a species from the pack that owns it.
    pub fn remove_form(&mut self, sd: &SdCard, species: &Ref, form: u16) -> Result<(), String> {
        let place = self
            .packs
            .iter()
            .position(|pack| self.is_active(&pack.id) && pack.forms.iter().any(|f| f.species == *species && f.form == form))
            .ok_or("No installed pack owns this form.")?;
        let old = self.packs[place].clone();
        let mut pack = old.clone();
        pack.forms.retain(|f| !(f.species == *species && f.form == form));
        pack.icons.retain(|i| !(i.species == *species && i.form == form && i.game_file.is_none()));
        pack.icon_files.retain(|file, _| pack.icons.iter().any(|i| i.file == *file));
        self.store_user_pack(sd, Some(&old), pack, None)
    }

    /// Writes the pack of the user on the SD card and installs it. `new_model` is a model that the pack does not have yet. Nothing changes
    /// when this returns an error.
    fn store_user_pack(&mut self, sd: &SdCard, old: Option<&Pack>, mut pack: Pack, new_model: Option<(String, Vec<Vec<u8>>)>) -> Result<(), String> {
        let target = sd.path(&pack_path(&pack.id))?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let temporary = target.with_extension("gen6pack.new");
        // A note about a model that nothing uses any more (the model was taken away, or its species was deleted) goes away.
        let used: Vec<String> = pack.model_refs().into_iter().filter_map(|model| match model {
            ModelRef::File { file } => Some(file.clone()),
            ModelRef::Native { .. } => None,
        }).collect();
        pack.borrowed_models.retain(|name, _| used.contains(name));
        let mut old_models = old.map(Pack::models);
        pack.save_with_models(&temporary, &mut |model| match &new_model {
            Some((name, files)) if model == name => Ok(files.clone()),
            _ => old_models.as_mut().ok_or_else(|| format!("The model '{model}' has no files."))?(model),
        })?;
        // The old file is closed before the new one takes its place.
        drop(old_models);
        std::fs::rename(&temporary, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        pack.file = Some(target);
        let before = (self.registry.clone(), self.packs.clone());
        if let Err(message) = self.install(pack) {
            (self.registry, self.packs) = before;
            return Err(message);
        }
        Ok(())
    }

    /// The `model_form` of a model of a pack, as the plugin reads it.
    fn model_form(&self, pack: &str, model: Option<&ModelRef>) -> u16 {
        match model {
            None => 0,
            Some(ModelRef::Native { native }) => 0x8000 | native,
            Some(ModelRef::File { file }) => self.registry.models.iter().position(|m| m.pack == pack && m.name == *file).map_or(0, carrier_form),
        }
    }

    /// The table for the plugin. A species or a form of a pack that is not active is an empty entry.
    pub fn table(&self) -> Result<Table, String> {
        let mut table = Table::default();
        for (place, registered) in self.registry.species.iter().enumerate() {
            let id = FIRST_SPECIES + place as u16;
            let found = self.is_active(&registered.pack).then(|| self.packs.iter().find(|p| p.id == registered.pack)).flatten().and_then(|pack| pack.species.iter().find(|s| s.name == registered.name));
            table.species.push(match found {
                Some(species) => SpeciesRecord {
                    id,
                    model_form: self.model_form(&registered.pack, Some(&species.model)),
                    name: species.name.clone(),
                    data: species.data_bytes()?,
                    moves: species.moves.iter().map(|m| (m.id, m.level)).collect(),
                    // An evolution to a species that is not there any more is dropped.
                    evolutions: species.evolutions.iter().filter_map(|e| Some((e.method, e.arg, self.resolve(&e.species)?))).collect(),
                },
                None => SpeciesRecord { id, model_form: 0, name: String::new(), data: vec![0; crate::pack::DATA_SIZE], moves: Vec::new(), evolutions: Vec::new() },
            });
        }
        for registered in self.forms_in_order() {
            let found = self.is_active(&registered.pack).then(|| self.packs.iter().find(|p| p.id == registered.pack)).flatten().and_then(|pack| pack.forms.iter().find(|f| f.species == registered.species && f.form == registered.form));
            let species = self.resolve(&registered.species).unwrap_or(0);
            let rank = table.forms.iter().filter(|other| other.species == species).count();
            let legacy = crate::table::legacy_mega(rank);
            table.forms.push(match found {
                // A form of a species of the game has its model in the list of that species, not in a carrier.
                Some(form) => FormRecord { species, form: form.form, model_form: if registered.slots > 0 { 0 } else { self.model_form(&registered.pack, form.model.as_ref()) }, data: form.data_bytes()?, mega: if is_gigantamax(&form.name) { crate::table::MegaCondition::Never } else { form.mega.unwrap_or(legacy) }, gender: form.gender },
                None => FormRecord { species, form: registered.form, model_form: 0, data: vec![0; crate::pack::DATA_SIZE], mega: crate::table::MegaCondition::Never, gender: None },
            });
        }
        Ok(table)
    }

    /// The file of the moves of the forms: `SFM2`, the number of forms, then for each of them its species, its number and
    /// `table::MAX_MOVES` moves with their levels, like a species of the table.
    pub fn form_moves(&self) -> Vec<u8> {
        let mut entries = Vec::new();
        let mut count = 0u32;
        for registered in &self.registry.forms {
            if !self.is_active(&registered.pack) {
                continue;
            }
            let found = self.packs.iter().find(|p| p.id == registered.pack).and_then(|pack| pack.forms.iter().find(|f| f.species == registered.species && f.form == registered.form));
            let (Some(form), Some(species)) = (found.filter(|f| !f.moves.is_empty()), self.resolve(&registered.species)) else { continue };
            entries.extend_from_slice(&species.to_le_bytes());
            entries.extend_from_slice(&form.form.to_le_bytes());
            for place in 0..crate::pack::MAX_MOVES {
                let (id, level) = form.moves.get(place).map_or((0, 0), |m| (m.id, m.level));
                entries.extend_from_slice(&id.to_le_bytes());
                entries.extend_from_slice(&[level, 0]);
            }
            count += 1;
        }
        let mut out = b"SFM2".to_vec();
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&entries);
        out
    }

    /// The file of the Gigantamax forms: `SGMX`, their number, then for each of them its species, the form that takes it and
    /// its own number. A Gigantamax form is never a Mega Evolution.
    pub fn gigantamax(&self) -> Vec<u8> {
        let mut entries = Vec::new();
        for registered in &self.registry.forms {
            if !self.is_active(&registered.pack) {
                continue;
            }
            let found = self.packs.iter().find(|p| p.id == registered.pack).and_then(|pack| pack.forms.iter().find(|f| f.species == registered.species && f.form == registered.form));
            let (Some(form), Some(species)) = (found.filter(|f| is_gigantamax(&f.name)), self.resolve(&registered.species)) else { continue };
            // Urshifu has a Gigantamax form for each of its two styles.
            let from = u16::from(form.name.ends_with("Rapid Strike"));
            entries.extend_from_slice(&[species, from, form.form]);
        }
        let mut out = b"SGMX".to_vec();
        out.extend_from_slice(&(entries.len() as u32 / 3).to_le_bytes());
        out.extend(entries.iter().flat_map(|value| value.to_le_bytes()));
        out
    }

    /// The file of the fusions of the DNA Splicers: a line `body,parts,fusion` (the numbers of the species) for each fusion of the active packs.
    /// Two packs can have the same pair: the first one counts.
    pub fn fusions(&self) -> String {
        let mut out = String::from("# body,parts,fusion\n");
        let mut pairs = std::collections::HashSet::new();
        for entry in self.packs.iter().filter(|pack| self.is_active(&pack.id)).flat_map(|pack| &pack.fusions) {
            let (Some(body), Some(parts), Some(fusion)) = (self.resolve(&entry.body), self.resolve(&entry.parts), self.resolve(&entry.fusion)) else { continue };
            if pairs.insert((body, parts)) {
                out.push_str(&format!("{body},{parts},{fusion}\n"));
            }
        }
        out
    }

    /// Writes the registry, the packs and the table on the SD card, and tells the plugin. The file of each pack is copied to the
    /// SD card (with its models); a pack that has no file is written without models.
    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        let table = self.table()?.to_bytes()?;
        for pack in &mut self.packs {
            let target = sd.path(&pack_path(&pack.id))?;
            match pack.file.clone() {
                Some(source) if source == target => {}
                Some(source) => {
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
                    }
                    std::fs::copy(&source, &target).map_err(|e| format!("{} to {}: {e}", source.display(), target.display()))?;
                    pack.file = Some(target);
                }
                None => {
                    sd.write(&pack_path(&pack.id), &pack.to_zip()?)?;
                    pack.file = Some(target);
                }
            }
        }
        sd.write(REGISTRY_PATH, serde_json::to_string_pretty(&self.registry).map_err(|e| e.to_string())?.as_bytes())?;
        sd.write(FORM_MOVES_PATH, &self.form_moves())?;
        sd.write(GIGANTAMAX_PATH, &self.gigantamax())?;
        sd.write(FUSIONS_PATH, self.fusions().as_bytes())?;
        sd.write(TABLE_PATH, &table)?;
        sd.mark_changed(TABLE_PATH)
    }

    /// Writes the models of the active packs in `folder` (`species/model` of the SD card, see `SdCard::models_folder`), where the plugin
    /// reads them. Gives the number of models written.
    ///
    /// The plugin reads a model of a Pokémon as 8 files of the archive 8, and the file 0 of the archive is the list that
    /// tells, for each species, the place of its first model and the number of models. The new models are slots after the
    /// last slot of the game, in a block for each carrier species:
    ///
    /// - the list (`0.raw`) is the list of the game, with the first slot and the count of each carrier changed, and one entry
    ///   for each new slot (the entry of the own model of the carrier for its slot 0, zeros for the models of the packs),
    /// - the slot 0 of a carrier is its own model, copied from the archive, and the next slots are the models of the packs in
    ///   the order of the registry,
    /// - `<file>.pc` has the size of the file (4 bytes) and its data, and `index.bin` lists the files (number and size,
    ///   sorted by number).
    ///
    /// The files of an earlier write that are not needed any more are removed. A model of a pack that was removed has
    /// its slot but no files.
    pub fn write_models(&self, folder: &Path, dump: &Dump) -> Result<usize, String> {
        let replacements: Vec<(&Pack, &ModelReplacement)> = self.packs.iter().filter(|p| self.is_active(&p.id)).flat_map(|p| p.replacements.iter().map(move |r| (p, r))).collect();
        if self.registry.models.is_empty() && self.registry.forms.iter().all(|f| f.slots == 0) && replacements.is_empty() && self.registry.idle_glow.is_empty() && self.registry.model_edits.is_empty() && self.registry.model_pictures.is_empty() {
            // Nothing is left to write: the files of an earlier write must not stay (the plugin would still load the old models).
            if folder.exists() {
                std::fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            }
            return Ok(0);
        }
        let archive = Garc::open(&dump.archive(MODEL_ARCHIVE)).map_err(|e| format!("Archive {MODEL_ARCHIVE}: {e}"))?;
        let mut list = game_file(&archive, 0).ok_or("The list of the models is missing in the archive.")?;
        let entry = |list: &[u8], species: usize| -> Option<(usize, usize, u8)> {
            let at = species.checked_sub(1)? * 4;
            let bytes = list.get(at..at + 4)?;
            Some((u16::from_le_bytes([bytes[0], bytes[1]]) as usize, bytes[2] as usize, bytes[3]))
        };
        let per_slot = SPECIES_ENTRIES * 4;
        if list.len() < per_slot || (list.len() - per_slot) % 2 != 0 {
            return Err("The list of the models has a size that this program does not know.".into());
        }
        let slots = (list.len() - per_slot) / 2;
        let last = (1..=SPECIES_ENTRIES).filter_map(|species| entry(&list, species)).filter(|e| e.1 > 0).map(|(first, count, _)| first + count).max().ok_or("The list of the models is empty.")?;
        if last != slots {
            return Err(format!("The list of the models has {slots} slots but its species use {last}."));
        }
        let mut slot_entries = list[per_slot..].to_vec();
        list.truncate(per_slot);
        let older = if dump.game().is_x_y() { Some(OlderTemplates::read(&archive, &list)?) } else { None };

        let mut files = ModelFolder::open(folder, maker(&dump.archive(MODEL_ARCHIVE)))?;
        let write = |id: usize, bytes: &[u8]| files.write(id, bytes);

        // The blocks of the carriers, one after the other after the slots of the game.
        let mut block_start = [0usize; CARRIERS.len()];
        let mut next = slots;
        for (place, species) in CARRIERS.iter().enumerate() {
            let used = self.registry.models.len().saturating_sub(place * MODELS_PER_CARRIER).min(MODELS_PER_CARRIER);
            let (first, count, flags) = entry(&list, *species as usize).ok_or("A carrier is not in the list of the models.")?;
            if count != 1 {
                return Err(format!("The carrier species {species} has {count} models: this program expects 1."));
            }
            if used == 0 {
                continue;
            }
            block_start[place] = next;
            let at = (*species as usize - 1) * 4;
            list[at..at + 2].copy_from_slice(&(next as u16).to_le_bytes());
            list[at + 2] = u8::try_from(1 + used).map_err(|_| "A carrier has too many models.".to_string())?;
            list[at + 3] = flags | 4;
            // The slot 0: the own model of the carrier, with its entry of the list. The models of the packs have zeros.
            slot_entries.resize(2 * (next + 1 + used), 0);
            let own = [slot_entries[2 * first], slot_entries[2 * first + 1]];
            slot_entries[2 * next..2 * next + 2].copy_from_slice(&own);
            for file in 0..MODEL_FILES {
                let bytes = game_file(&archive, gen6_core::game::Game::model_file(first) + file).ok_or_else(|| format!("The model of the species {species} is cut."))?;
                write(gen6_core::game::Game::model_file(next) + file, &bytes)?;
            }
            next += 1 + used;
        }

        // The species of the game that have forms with models of their own: the list of the species is moved to the end, with
        // its own models copied from the archive, and the models of the forms after them (one or two slots for each form, in the
        // order of the registry).
        let mut written = 0;
        let mut readers = Readers::default();
        let mut extended: Vec<u16> = Vec::new();
        for form in self.registry.forms.iter().filter(|f| f.slots > 0) {
            if let Ref::Game(number) = form.species {
                if !extended.contains(&number) {
                    extended.push(number);
                }
            }
        }
        for (_, replacement) in &replacements {
            if !extended.contains(&replacement.species) {
                extended.push(replacement.species);
            }
        }
        // The data of the species gives the number of forms that the game has: the numbers of the packs start after them.
        let data = Garc::open(&dump.archive(SPECIES_DATA_ARCHIVE)).map_err(|e| format!("Archive {SPECIES_DATA_ARCHIVE}: {e}"))?;
        for species in extended {
            let (first, count, flags) = entry(&list, species as usize).ok_or_else(|| format!("The species {species} is not in the list of the models."))?;
            let game_forms = game_file(&data, species as usize).and_then(|bytes| bytes.get(FORM_COUNT).copied()).ok_or_else(|| format!("The data of the species {species} is missing."))?.max(1);
            let numbers: std::collections::BTreeSet<u16> = self.registry.forms.iter().filter(|f| f.species == Ref::Game(species)).map(|f| f.form).collect();
            let owned: Vec<&RegisteredForm> = self.forms_in_order().into_iter().filter(|f| f.slots > 0 && f.species == Ref::Game(species)).collect();
            let extra: usize = owned.iter().map(|f| f.slots as usize).sum();
            // A number with no form, because no installed pack has it, keeps its place: the game finds a model by the number.
            let gaps = |from: u16, to: u16| (from..to).filter(|number| !numbers.contains(number)).count();
            let last_form = owned.iter().map(|f| f.form).max().unwrap_or(0);
            let total = count + extra + gaps(game_forms.into(), last_form);
            let start = next;
            slot_entries.resize(2 * (start + total), 0);
            for slot in 0..count {
                slot_entries.copy_within(2 * (first + slot)..2 * (first + slot) + 2, 2 * (start + slot));
                for file in 0..MODEL_FILES {
                    let bytes = game_file(&archive, gen6_core::game::Game::model_file(first + slot) + file).ok_or_else(|| format!("The model of the species {species} is cut."))?;
                    write(gen6_core::game::Game::model_file(start + slot) + file, &bytes)?;
                }
            }
            let at = (species as usize - 1) * 4;
            list[at..at + 2].copy_from_slice(&(start as u16).to_le_bytes());
            list[at + 2] = u8::try_from(total).map_err(|_| format!("The species {species} has too many models."))?;
            list[at + 3] = flags | 4;
            let mut offset = count;
            let mut number = u16::from(game_forms);
            for registered in owned {
                // The places with no form show the normal model.
                for _ in 0..gaps(number, registered.form) {
                    slot_entries.copy_within(2 * first..2 * first + 2, 2 * (start + offset));
                    for file in 0..MODEL_FILES {
                        let bytes = game_file(&archive, gen6_core::game::Game::model_file(first) + file).ok_or_else(|| format!("The model of the species {species} is cut."))?;
                        write(gen6_core::game::Game::model_file(start + offset) + file, &bytes)?;
                    }
                    offset += 1;
                }
                number = number.max(registered.form + 1);
                let form = self.packs.iter().find(|p| p.id == registered.pack && self.is_active(&p.id)).and_then(|pack| pack.forms.iter().find(|f| f.species == registered.species && f.form == registered.form).map(|form| (pack, form)));
                if let Some((pack, form)) = form {
                    for (place, model) in [form.model.as_ref(), form.female_model.as_ref()].into_iter().flatten().enumerate() {
                        let ModelRef::File { file: name } = model else { continue };
                        files.write_model(gen6_core::game::Game::model_file(start + offset + place), pack, name, &mut readers, older.as_ref())?;
                        written += 1;
                    }
                }
                offset += registered.slots as usize;
            }
            // The models that replace the models of the game: they come last, so they win over the models of the forms.
            for (pack, replacement) in replacements.iter().filter(|(_, r)| r.species == species && (r.slot as usize) < total) {
                files.write_model(gen6_core::game::Game::model_file(start + replacement.slot as usize), pack, &replacement.model, &mut readers, older.as_ref())?;
                written += 1;
            }
            next += total;
        }

        // The models of the packs: some threads read, convert (long for X and Y) and write them, so only a few models are in memory together.
        let models: Vec<_> = self.registry.models.iter().enumerate().filter_map(|(index_in_registry, model)| {
            let pack = self.packs.iter().find(|p| p.id == model.pack && self.is_active(&p.id))?;
            Some((index_in_registry, pack, &model.name))
        }).collect();
        let mut names: std::collections::HashMap<&str, std::collections::HashSet<String>> = std::collections::HashMap::new();
        let models: Vec<_> = models.into_iter().filter(|(_, pack, name)| {
            // A model that the pack does not have any more (an imported model that was reset) keeps its slot, empty.
            names.entry(pack.id.as_str()).or_insert_with(|| pack.model_names().into_iter().map(Into::into).collect()).contains(name.as_str())
        }).collect();
        written += in_parallel(&models, |readers: &mut Readers, &(index_in_registry, pack, name)| {
            let (carrier, form) = (index_in_registry / MODELS_PER_CARRIER, index_in_registry % MODELS_PER_CARRIER + 1);
            let first = gen6_core::game::Game::model_file(block_start[carrier] + form);
            files.write_model(first, pack, name, readers, older.as_ref())
        })?
        .len();

        // What the user chose for single models: each changed file keeps a copy of the file without the choices beside it, so that
        // `apply_model` can write one model again.
        for (species, slot) in self.chosen_models(|species| entry(&list, species as usize).map_or(0, |e| e.1)) {
            let Some((first, count, _)) = entry(&list, species as usize) else { continue };
            if usize::from(slot) >= count {
                continue;
            }
            let model_first = gen6_core::game::Game::model_file(first + usize::from(slot));
            let changes = self.user_edits(species, slot, model_first, &|id| files.read(id).or_else(|| game_file(&archive, id)))?;
            for (id, bytes) in changes {
                if let Some(before) = files.read(id).or_else(|| game_file(&archive, id)) {
                    files.write_copy(id, &before)?;
                }
                files.write(id, &bytes)?;
            }
        }

        list.extend_from_slice(&slot_entries);
        let mut raw = (list.len() as u32).to_le_bytes().to_vec();
        raw.extend_from_slice(&list);
        let menus = files.write_menu_models(&list)?;
        files.close(&raw, &menus)?;
        Ok(written)
    }

    /// True when the user did not turn the thing off (the key is for example `PackIcon::key`).
    pub fn is_enabled(&self, pack: &str, key: &str) -> bool {
        self.registry.packs.iter().find(|p| p.id == pack).map_or(true, |p| !p.disabled.iter().any(|k| k == key))
    }

    /// Turns a thing of a pack on or off. Call `write_icons` (or `apply`) to write the change on the SD card.
    pub fn set_enabled(&mut self, pack: &str, key: &str, enabled: bool) {
        if let Some(installed) = self.registry.packs.iter_mut().find(|p| p.id == pack) {
            installed.disabled.retain(|k| k != key);
            if !enabled {
                installed.disabled.push(key.to_string());
            }
        }
    }

    /// Writes the icons of the active packs on the SD card: `species/icon/<file>.bin` and the table `species/icon_map.bin`.
    ///
    /// An icon with a `game_file` replaces that file of the game. The icon of a species of a pack gets the file
    /// `FIRST_PACK_ICON` plus the place of the species in the registry. A later pack wins over an earlier one, and the pack of the
    /// user wins over every other one. The files that an earlier call wrote and that no pack asks for now are removed (the list is in
    /// `species/icon_state.json`, on the computer). Returns the number of files that the packs ask for.
    pub fn write_icons(&self, sd: &SdCard) -> Result<usize, String> {
        sd.batch(|| self.write_icons_now(sd))
    }

    fn write_icons_now(&self, sd: &SdCard) -> Result<usize, String> {
        let (files, map) = self.icon_choices();
        let files: std::collections::BTreeMap<u16, Vec<u8>> = in_parallel(&files.into_iter().collect::<Vec<_>>(), |_: &mut (), &(file, png)| Ok((file, icon_file_bytes(png)?)))?.into_iter().collect();
        let previous: Vec<u16> = sd.read(ICON_STATE_PATH).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for old in previous {
            if !files.contains_key(&old) {
                remove_icon(sd, old)?;
            }
        }
        for (file, bytes) in &files {
            write_icon(sd, *file, bytes)?;
        }
        write_icon_map(sd, &map)?;
        let list: Vec<u16> = files.keys().copied().collect();
        sd.write(ICON_STATE_PATH, &serde_json::to_vec(&list).map_err(|e| e.to_string())?)?;
        self.write_item_icons(sd)?;
        self.write_files(sd)?;
        Ok(files.len())
    }

    /// Writes the icon of one species of a pack on the SD card, and the table of the icons: the other files stay as they are.
    pub fn write_species_icon(&self, sd: &SdCard, name: &str) -> Result<(), String> {
        let number = self.number_of(name).ok_or_else(|| format!("The species '{name}' has no number."))?;
        self.write_one_icon(sd, FIRST_PACK_ICON + (number - FIRST_PACK_SPECIES))
    }

    /// Writes the icon of one form that a pack adds on the SD card, and the table of the icons.
    pub fn write_form_icon(&self, sd: &SdCard, species: &Ref, form: u16) -> Result<(), String> {
        let file = self.form_icon_file(species, form).ok_or_else(|| format!("The form {form} is not a form that a pack adds."))?;
        self.write_one_icon(sd, file)
    }

    fn write_one_icon(&self, sd: &SdCard, file: u16) -> Result<(), String> {
        let (files, map) = self.icon_choices();
        let mut state: Vec<u16> = sd.read(ICON_STATE_PATH).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        state.retain(|&other| other != file);
        match files.get(&file) {
            Some(png) => {
                write_icon(sd, file, &icon_file_bytes(png)?)?;
                state.push(file);
                state.sort_unstable();
            }
            None => remove_icon(sd, file)?,
        }
        write_icon_map(sd, &map)?;
        sd.write(ICON_STATE_PATH, &serde_json::to_vec(&state).map_err(|e| e.to_string())?)?;
        Ok(())
    }

    /// The picture that wins for each icon file that the active packs give, and the entries of the table of the icons (species, form,
    /// file).
    fn icon_choices(&self) -> (std::collections::BTreeMap<u16, &[u8]>, Vec<(u16, u16, u16)>) {
        let mut files: std::collections::BTreeMap<u16, &[u8]> = Default::default();
        let mut map: Vec<(u16, u16, u16)> = Vec::new();
        let mut packs: Vec<&Pack> = self.packs.iter().filter(|pack| self.is_active(&pack.id)).collect();
        // The pack of HOME icons comes after the packs of species, which have icons of their own; the pack of the user comes
        // last. The last one wins.
        packs.sort_by_key(|pack| (pack.id == REPLACEMENT_PACK, pack.id == HOME_ICON_PACK));
        for pack in packs {
            for icon in &pack.icons {
                if !self.is_enabled(&pack.id, &icon.key()) {
                    continue;
                }
                let Some(png) = pack.icon_files.get(&icon.file) else { continue };
                let (file, entry) = match (&icon.species, icon.game_file) {
                    (Ref::Game(_), Some(file)) if !gen6_core::game::Game::current().is_x_y() => (file, None),
                    (Ref::Game(_), Some(file)) => match crate::icons_x_y::file(file) {
                        Some(file) => (file, None),
                        None => continue,
                    },
                    (Ref::Key(name), None) if icon.form == 0 => {
                        let Some(place) = self.registry.species.iter().position(|s| &s.name == name) else { continue };
                        (FIRST_PACK_ICON + place as u16, Some((FIRST_PACK_SPECIES + place as u16, 0u16)))
                    }
                    (species, None) if icon.form != 0 => {
                        let (Some(number), Some(file)) = (self.resolve(species), self.form_icon_file(species, icon.form)) else { continue };
                        (file, Some((number, icon.form)))
                    }
                    _ => continue,
                };
                files.insert(file, png);
                if let Some((species, form)) = entry {
                    map.retain(|&(s, f, _)| (s, f) != (species, form));
                    map.push((species, form, file));
                }
            }
        }
        map.sort_unstable();
        (files, map)
    }

    /// Writes the files of the game that the active packs replace (musics, characters, see [`crate::pack::PackFile`]) where the
    /// plugin reads them. `write_icons` calls it.
    ///
    /// A later pack wins over an earlier one for the same file. The files that an earlier call wrote and that no pack asks for now
    /// are removed: the game has its own file again (the list is in `pack_files_state.json`, on the computer). A file that the
    /// Music or the Character page wrote is replaced by the file of a pack. Returns the number of files that the packs ask for.
    pub fn write_files(&self, sd: &SdCard) -> Result<usize, String> {
        sd.batch(|| self.write_files_now(sd))
    }

    fn write_files_now(&self, sd: &SdCard) -> Result<usize, String> {
        use std::collections::BTreeMap;
        // The place on the SD card of each file, and the pack and the file that give it.
        let mut wanted: BTreeMap<String, (&crate::Pack, &crate::pack::PackFile)> = BTreeMap::new();
        for pack in &self.packs {
            if !self.is_active(&pack.id) {
                continue;
            }
            for file in &pack.files {
                // The numbers of the characters and the new files are those of Omega Ruby and Alpha Sapphire, which take them from
                // X and Y: X and Y have this content already. A music goes by the name of its file, and the types have the same numbers.
                let for_x_y = matches!(file.kind, crate::pack::FileKind::Music | crate::pack::FileKind::NewItem | crate::pack::FileKind::TypeIcon);
                let other_game = gen6_core::game::Game::current().is_x_y() && !for_x_y;
                if self.is_enabled(&pack.id, &file.key()) && file.problem().is_none() && !other_game {
                    wanted.insert(file.sd_path(), (pack, file));
                }
            }
        }
        let state_path = "pack_files_state.json";
        let previous: Vec<String> = sd.read(state_path).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for old in &previous {
            if !wanted.contains_key(old) && sd.remove(old)? {
                sd.mark_changed(old)?;
            }
        }
        for (path, (pack, file)) in &wanted {
            let bytes = pack.read_file(&file.file)?;
            // A new item that the user made with the same number stays.
            if file.kind == crate::pack::FileKind::NewItem && !previous.contains(path) && sd.read(path).is_some_and(|own| own != bytes) {
                return Err(format!("The pack '{}' needs {path}, but your card has a new item with this number: give your item another number first.", pack.id));
            }
            if sd.read(path).as_deref() != Some(bytes.as_slice()) {
                sd.write(path, &bytes)?;
                sd.mark_changed(path)?;
            }
        }
        let list: Vec<&String> = wanted.keys().collect();
        if list.is_empty() {
            sd.remove(state_path)?;
        } else {
            sd.write(state_path, &serde_json::to_vec(&list).map_err(|e| e.to_string())?)?;
        }
        Ok(wanted.len())
    }

    /// Writes the item icons of the active packs on the SD card: `item/icon/<file>.bin`, where the Item page also writes the
    /// pictures that the user changes. `write_icons` calls it.
    ///
    /// A later pack wins over an earlier one, and a pack wins over a picture of the Item page for the same file. The files that
    /// an earlier call wrote and that no pack asks for now are removed: the game shows its own picture again (the list is in
    /// `item/icon_state.json`, on the computer). Returns the number of files that the packs ask for.
    pub fn write_item_icons(&self, sd: &SdCard) -> Result<usize, String> {
        sd.batch(|| self.write_item_icons_now(sd))
    }

    fn write_item_icons_now(&self, sd: &SdCard) -> Result<usize, String> {
        use std::collections::BTreeMap;
        let mut pictures: BTreeMap<u16, &Vec<u8>> = BTreeMap::new();
        for pack in &self.packs {
            if !self.is_active(&pack.id) {
                continue;
            }
            for icon in &pack.item_icons {
                if !self.is_enabled(&pack.id, &icon.key()) {
                    continue;
                }
                let Some(png) = pack.item_icon_files.get(&icon.file) else { continue };
                let file = if gen6_core::game::Game::current().is_x_y() { gen6_core::item_icons::x_y_file(icon.game_file) } else { Some(icon.game_file) };
                if let Some(file) = file {
                    pictures.insert(file, png);
                }
            }
        }
        let files: BTreeMap<u16, Vec<u8>> = in_parallel(&pictures.into_iter().collect::<Vec<_>>(), |_: &mut (), &(file, png)| Ok((file, item_icon_file_bytes(png)?)))?.into_iter().collect();
        let state_path = "item/icon_state.json";
        let previous: Vec<u16> = sd.read(state_path).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for old in previous {
            if !files.contains_key(&old) {
                let path = format!("item/icon/{old}.bin");
                if sd.remove(&path)? {
                    sd.mark_changed(&path)?;
                }
            }
        }
        for (file, bytes) in &files {
            let path = format!("item/icon/{file}.bin");
            if sd.read(&path).as_deref() != Some(bytes.as_slice()) {
                sd.write(&path, bytes)?;
                sd.mark_changed(&path)?;
            }
        }
        let list: Vec<u16> = files.keys().copied().collect();
        if list.is_empty() {
            sd.remove(state_path)?;
        } else {
            sd.write(state_path, &serde_json::to_vec(&list).map_err(|e| e.to_string())?)?;
        }
        Ok(files.len())
    }

    /// True when the waiting motions of a model keep the glow of the attacks on (see [`GlowChoice`]).
    pub fn glow_on(&self, species: u16, slot: u8) -> bool {
        self.registry.idle_glow.iter().any(|c| c.species == species && (c.slot < 0 || c.slot == i16::from(slot)))
    }

    /// Turns the glow of a model on or off. Call [`Library::apply_models`] to write the change on the SD card.
    pub fn set_glow(&mut self, species: u16, slot: i16, on: bool) {
        self.registry.idle_glow.retain(|c| !(c.species == species && c.slot == slot));
        if on {
            self.registry.idle_glow.push(GlowChoice { species, slot });
        }
    }

    /// The changes of the settings file of a model (see [`ModelEdit`]).
    pub fn model_edit(&self, species: u16, slot: u8) -> Option<&ModelEdit> {
        self.registry.model_edits.iter().find(|e| e.species == species && e.slot == slot)
    }

    /// Sets the changes of the settings file of a model. `None` puts the file of the game back. Call [`Library::apply_models`] to write it.
    pub fn set_model_edit(&mut self, species: u16, slot: u8, edit: Option<ModelEdit>) {
        self.registry.model_edits.retain(|e| !(e.species == species && e.slot == slot));
        self.registry.model_edits.extend(edit.filter(|e| e.shadow.is_some() || e.numbers.is_some() || e.colors.is_some() || e.base_colors.as_ref().is_some_and(|b| !b.is_empty())));
    }

    /// Writes the registry and the models, and tells the plugin: what a change of the glow needs.
    /// The pixels of a picture that the user painted, when there is one.
    pub fn model_picture(&self, species: u16, slot: u8, shiny: bool, name: &str) -> Option<&[u8]> {
        self.pictures.iter().find(|(p, _)| (p.species, p.slot, p.shiny) == (species, slot, shiny) && p.name == name).map(|(_, rgba)| rgba.as_slice())
    }

    /// Keeps a painted picture (`None` goes back to the picture of the game). Call [`Library::apply_models`] to write it.
    pub fn set_model_picture(&mut self, sd: &SdCard, picture: ModelPicture, rgba: Option<Vec<u8>>) -> Result<(), String> {
        self.registry.model_pictures.retain(|p| *p != picture);
        self.pictures.retain(|(p, _)| *p != picture);
        match rgba {
            Some(rgba) => {
                sd.write(&picture.path(), &rgba)?;
                self.registry.model_pictures.push(picture.clone());
                self.pictures.push((picture, rgba));
            }
            None => {
                let file = sd.path(&picture.path())?;
                if file.is_file() {
                    std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                }
            }
        }
        Ok(())
    }

    /// The models that have a choice of the user. `count` gives the number of models of a species.
    fn chosen_models(&self, count: impl Fn(u16) -> usize) -> std::collections::BTreeSet<(u16, u8)> {
        let mut out = std::collections::BTreeSet::new();
        for choice in &self.registry.idle_glow {
            match u8::try_from(choice.slot) {
                Ok(slot) => {
                    out.insert((choice.species, slot));
                }
                Err(_) => out.extend((0..count(choice.species).min(256)).map(|slot| (choice.species, slot as u8))),
            }
        }
        out.extend(self.registry.model_edits.iter().map(|c| (c.species, c.slot)));
        out.extend(self.pictures.iter().map(|(p, _)| (p.species, p.slot)));
        out
    }

    /// The files of a model that the choices of the user change, with their new bytes. `model_first` is the first file of the
    /// model and `read` gives a file without the choices.
    fn user_edits(&self, species: u16, slot: u8, model_first: usize, read: &dyn Fn(usize) -> Option<Vec<u8>>) -> Result<std::collections::BTreeMap<usize, Vec<u8>>, String> {
        let mut out: std::collections::BTreeMap<usize, Vec<u8>> = std::collections::BTreeMap::new();
        let motions = model_first + BATTLE_MOTION_FILE;
        let current = |out: &std::collections::BTreeMap<usize, Vec<u8>>, id: usize| out.get(&id).cloned().or_else(|| read(id));
        // The waiting motions that keep the glow of the attacks on.
        if self.glow_on(species, slot) {
            if let Some(bytes) = current(&out, motions) {
                if let Some(changed) = gen6_core::glow::keep_on(bytes).map_err(|e| format!("The motions of the species {species}: {e}"))? {
                    out.insert(motions, changed);
                }
            }
        }
        // The settings file (numbers and shiny colors) and the model (its own colors and its shadow).
        for edit in self.registry.model_edits.iter().filter(|e| (e.species, e.slot) == (species, slot)) {
            if edit.numbers.is_some() || edit.colors.is_some() {
                let id = model_first + gen6_core::model_settings::FILE_OFFSET;
                if let Some(original) = current(&out, id) {
                    let changed = gen6_core::model_settings::rewrite(&original, edit.numbers.as_ref(), edit.colors.as_deref()).map_err(|e| format!("The settings of the species {species}: {e}"))?;
                    out.insert(id, changed);
                }
            }
            if let Some(base) = edit.base_colors.as_ref().filter(|b| !b.is_empty()) {
                if let Some(original) = current(&out, model_first) {
                    let changes: Vec<(String, u8, [u8; 3])> = base.iter().map(|c| (c.material.clone(), c.constant, c.rgb)).collect();
                    let fail = |e: String| format!("The colors of the species {species}: {e}");
                    // The file of the model is a bundle: its first resource is the model.
                    let (_, resources) = gen6_core::bundle::split(&original).map_err(fail)?;
                    let model = gen6_core::model_colors::write(resources.first().ok_or("The file of the model is empty.")?, &changes).map_err(fail)?;
                    out.insert(model_first, gen6_core::bundle::replace_part_with(&original, 0, &model, 1).map_err(fail)?);
                }
            }
            if let Some(shadow) = edit.shadow {
                if let Some(original) = current(&out, model_first) {
                    let fail = |e: String| format!("The shadow of the species {species}: {e}");
                    let (_, resources) = gen6_core::bundle::split(&original).map_err(fail)?;
                    let model = gen6_core::shading::write(resources.first().ok_or("The file of the model is empty.")?, shadow).map_err(fail)?;
                    out.insert(model_first, gen6_core::bundle::replace_part_with(&original, 0, &model, 1).map_err(fail)?);
                }
            }
        }
        // The painted pictures: each one takes the place of the pixels of the picture of the same name in the file of the pictures
        // (the file 2 of the model, or 3 for the shiny Pokémon).
        for (picture, rgba) in self.pictures.iter().filter(|(p, _)| (p.species, p.slot) == (species, slot)) {
            let id = model_first + 2 + usize::from(picture.shiny);
            let Some(bytes) = current(&out, id) else { continue };
            let fail = |e: String| format!("The picture {} of the species {species}: {e}", picture.name);
            let (_, resources) = gen6_core::bundle::split(&bytes).map_err(fail)?;
            let changed = gen6_core::model::replace_texture(resources.first().ok_or("The file of the pictures is empty.")?, &picture.name, rgba).map_err(fail)?;
            out.insert(id, gen6_core::bundle::replace_part_with(&bytes, 0, &changed, 1).map_err(fail)?);
        }
        Ok(out)
    }

    /// Writes the choices of the user for one model, without the other files of the card. When the card does not have what this needs, all the models are written (see [`Library::apply_models`]).
    pub fn apply_model(&mut self, sd: &SdCard, dump: &Dump, species: u16, slot: u8) -> Result<(), String> {
        let folder = sd.models_folder();
        // A card that an older version wrote has no copies of the files that it changed: only the whole write gives them back.
        let (true, Ok(raw), Ok(index_bytes)) = (folder.join(COPIES_MARK).is_file(), std::fs::read(folder.join("0.raw")), std::fs::read(folder.join("index.bin"))) else {
            return self.apply_models(sd, dump).map(|_| ());
        };
        let word = |at: usize| index_bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let mut index: std::collections::BTreeMap<u32, u32> = (0..word(0) as usize).map(|k| (word(4 + 8 * k), word(8 + 8 * k))).collect();
        let at = 4 + usize::from(species).saturating_sub(1) * 4;
        let Some(entry) = raw.get(at..at + 4).filter(|e| usize::from(slot) < usize::from(e[2])) else {
            return self.apply_models(sd, dump).map(|_| ());
        };
        let model_first = gen6_core::game::Game::model_file(usize::from(u16::from_le_bytes([entry[0], entry[1]])) + usize::from(slot));
        // The files of the model that are on the card, without the choices.
        let mut originals = std::collections::BTreeMap::new();
        let mut kept = std::collections::BTreeSet::new();
        for id in model_first..model_first + 8 {
            if let Ok(base) = std::fs::read(folder.join(format!("{id}.base"))) {
                originals.insert(id, base);
                kept.insert(id);
            } else if let Ok(written) = std::fs::read(folder.join(format!("{id}.pc"))) {
                originals.insert(id, written.get(4..).unwrap_or_default().to_vec());
            }
        }
        self.save(sd)?;
        let archive = Garc::open(&dump.archive(MODEL_ARCHIVE)).map_err(|e| format!("Archive {MODEL_ARCHIVE}: {e}"))?;
        let read = |id: usize| originals.get(&id).cloned().or_else(|| game_file(&archive, id));
        let changes = self.user_edits(species, slot, model_first, &read)?;
        for id in model_first..model_first + 8 {
            let changed = changes.get(&id);
            let Some(bytes) = changed.cloned().or_else(|| kept.contains(&id).then(|| originals[&id].clone())) else { continue };
            if changed.is_some() && !kept.contains(&id) {
                if let Some(before) = read(id) {
                    gen6_core::write_whole(&folder.join(format!("{id}.base")), before).map_err(|e| format!("The file {id}: {e}"))?;
                }
            }
            // A file that is back to the one of the game leaves the card: the plugin reads the game.
            if changed.is_none() && game_file(&archive, id).as_ref() == Some(&bytes) {
                for name in [format!("{id}.pc"), format!("{id}.base")] {
                    std::fs::remove_file(folder.join(name)).map_err(|e| format!("The file {id}: {e}"))?;
                }
                index.remove(&(id as u32));
                continue;
            }
            let mut data = (bytes.len() as u32).to_le_bytes().to_vec();
            data.extend_from_slice(&bytes);
            gen6_core::write_whole(&folder.join(format!("{id}.pc")), data).map_err(|e| format!("The file {id}: {e}"))?;
            index.insert(id as u32, bytes.len() as u32);
        }
        let mut out = (index.len() as u32).to_le_bytes().to_vec();
        for (id, size) in &index {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
        }
        gen6_core::write_whole(&folder.join("index.bin"), out).map_err(|e| format!("The list of the model files: {e}"))?;
        sd.bump_reload("species")
    }

    pub fn apply_models(&mut self, sd: &SdCard, dump: &Dump) -> Result<usize, String> {
        self.save(sd)?;
        let models = self.write_models(&sd.models_folder(), dump)?;
        sd.bump_reload("species")?;
        Ok(models)
    }

    /// Writes the names, the categories and the Pokédex entries of the species of the active packs into the files of texts of the
    /// SD card (`game_text/<language>/<file>.bin`): the line of a species is its number. The file of the card is the base when
    /// there is one, else the file of the game. Returns the number of files that changed.
    pub fn write_texts(&self, sd: &SdCard, dump: &Dump) -> Result<usize, String> {
        use gen6_core::text::{TextFile, LANGUAGES};
        self.write_texts_from(sd, &|language, file| {
            let archive = Garc::open(&dump.archive(LANGUAGES[language].archive))?;
            TextFile::from_bytes(archive.first_file(gen6_core::text::native(file)).ok_or_else(|| format!("The archive {} has no file {file}.", LANGUAGES[language].archive))?)
        })
    }

    /// [`Library::write_texts`] with the function that gives the file of the game for a language and a file number.
    fn write_texts_from(&self, sd: &SdCard, game_file: &dyn Fn(usize, usize) -> Result<gen6_core::text::TextFile, String>) -> Result<usize, String> {
        use gen6_core::text::{self, TextFile, LANGUAGES};
        // The files that give each field: the name, the category, and the entry of both versions of the game.
        const FIELDS: [(&str, &[usize]); 3] = [("name", &[98]), ("category", &[2]), ("entry", &[6, 7])];
        let mut files: std::collections::BTreeMap<(usize, usize), (TextFile, bool)> = std::collections::BTreeMap::new();
        for pack in self.packs.iter().filter(|pack| self.is_active(&pack.id)) {
            // A species that the user made before its texts were kept in the pack gets the first ones.
            let missing: Vec<_> = pack.species.iter().filter(|s| pack.id == REPLACEMENT_PACK && !pack.extras.contains_key(&s.name)).map(|s| (s.name.clone(), first_texts(&s.name))).collect();
            for (name, extras) in pack.extras.iter().chain(missing.iter().map(|(name, extras)| (name, extras))) {
                let Some(number) = self.number_of(name) else { continue };
                for (field, targets) in FIELDS {
                    let Some(by_language) = extras.texts.get(field) else { continue };
                    for (language, info) in LANGUAGES.iter().enumerate() {
                        let Some(value) = by_language.get(info.folder) else { continue };
                        // X and Y have one file for the entry of the Pokédex, where the other games have two.
                        for &file in targets.iter().filter(|&&file| gen6_core::game::Game::current().text_file(file).is_some()) {
                            if !files.contains_key(&(language, file)) {
                                let on_card = sd.read(&text::sd_path(language, file)).and_then(|bytes| TextFile::from_bytes(&bytes).ok());
                                let base = match on_card {
                                    Some(found) => found,
                                    None => game_file(language, file)?,
                                };
                                files.insert((language, file), (base, false));
                            }
                            let entry = files.get_mut(&(language, file)).unwrap();
                            let now = entry.0.text(usize::from(number));
                            // The texts of the species that the user made are a start: what the user wrote over them stays.
                            if pack.id == REPLACEMENT_PACK && now.as_deref().is_some_and(|text| !text.is_empty()) {
                                continue;
                            }
                            if now.as_deref() != Some(value.as_str()) {
                                entry.0.set_text_growing(usize::from(number), value).map_err(|e| format!("{name}: {e}"))?;
                                entry.1 = true;
                            }
                        }
                    }
                }
            }
        }
        let mut changed = 0;
        for ((language, file), (content, dirty)) in files {
            if dirty {
                let path = text::sd_path(language, file);
                sd.write(&path, &content.to_bytes())?;
                sd.mark_changed(&path)?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Writes the cries of the species of the active packs: `species/cry/<file>.bin`, where the file is `FIRST_NEW_SPECIES_FILE`
    /// plus the place of the species (the same place as the table). A cry that the user made for a species stays: only the cries that
    /// a pack gives are written, and the file of a species whose pack has no cry is not touched. Returns the number of files written.
    pub fn write_cries(&self, sd: &SdCard) -> Result<usize, String> {
        sd.batch(|| self.write_cries_now(sd))
    }

    fn write_cries_now(&self, sd: &SdCard) -> Result<usize, String> {
        let mut written = 0;
        for pack in self.packs.iter().filter(|pack| self.is_active(&pack.id)) {
            for species in &pack.species {
                let Some(bytes) = pack.cry_files.get(&crate::pack::cry_key(&species.name)) else { continue };
                let Some(number) = self.number_of(&species.name) else { continue };
                let path = format!("species/cry/{}.bin", FIRST_CRY_FILE + u32::from(number - FIRST_PACK_SPECIES));
                if sd.read(&path).as_deref() != Some(bytes.as_slice()) {
                    sd.write(&path, bytes)?;
                    sd.mark_changed(&path)?;
                    written += 1;
                }
            }
        }
        Ok(written)
    }

    /// Writes the Pokédex pictures of the species of the active packs: `species/picture/<file>.bin`, where the file is
    /// `FIRST_PICTURE_FILE` plus the place of the species, and the other colors `PICTURE_SHINY_OFFSET` files after. Returns the number
    /// of files written.
    pub fn write_pictures(&self, sd: &SdCard) -> Result<usize, String> {
        sd.batch(|| self.write_pictures_now(sd))
    }

    fn write_pictures_now(&self, sd: &SdCard) -> Result<usize, String> {
        let mut written = 0;
        for pack in self.packs.iter().filter(|pack| self.is_active(&pack.id)) {
            for species in &pack.species {
                let key = crate::pack::cry_key(&species.name);
                let Some(number) = self.number_of(&species.name) else { continue };
                let first = FIRST_PICTURE_FILE + u32::from(number - FIRST_PACK_SPECIES);
                for (name, file) in [(key.clone(), first), (format!("{key}.shiny"), first + PICTURE_SHINY_OFFSET)] {
                    let Some(bytes) = pack.picture_files.get(&name) else { continue };
                    let path = format!("species/picture/{file}.bin");
                    if sd.read(&path).as_deref() != Some(bytes.as_slice()) {
                        sd.write(&path, bytes)?;
                        sd.mark_changed(&path)?;
                        written += 1;
                    }
                }
            }
            for form in &pack.forms {
                let Some(icon_file) = self.form_icon_file(&form.species, form.form) else { continue };
                let first = FIRST_FORM_PICTURE + u32::from(icon_file - FIRST_FORM_ICON);
                let key = crate::pack::form_picture_key(&form.species, form.form);
                for (name, file) in [(key.clone(), first), (format!("{key}.shiny"), first + PICTURE_SHINY_OFFSET)] {
                    let Some(bytes) = pack.picture_files.get(&name) else { continue };
                    let path = format!("species/picture/{file}.bin");
                    if sd.read(&path).as_deref() != Some(bytes.as_slice()) {
                        sd.write(&path, bytes)?;
                        sd.mark_changed(&path)?;
                        written += 1;
                    }
                }
            }
        }
        Ok(written)
    }

    /// Writes everything: the registry, the packs and the table (see [`Library::save`]), the models (see
    /// [`Library::write_models`]) and the icons (see [`Library::write_icons`]).
    pub fn apply(&mut self, sd: &SdCard, dump: &Dump) -> Result<usize, String> {
        sd.batch(|| self.apply_all(sd, dump))
    }

    fn apply_all(&mut self, sd: &SdCard, dump: &Dump) -> Result<usize, String> {
        self.save(sd)?;
        let models = self.write_models(&sd.models_folder(), dump)?;
        // The list of the models is written without the SD card object: the plugin must read it again.
        sd.bump_reload("species")?;
        self.write_icons(sd)?;
        self.write_texts(sd, dump)?;
        self.write_cries(sd)?;
        self.write_pictures(sd)?;
        Ok(models)
    }
}

/// True for the name of a Gigantamax form.
fn is_gigantamax(name: &str) -> bool {
    name.starts_with("Gigantamax")
}

#[cfg(test)]
mod fusion_test {
    use super::*;
    use crate::pack::PackFusion;

    /// The file of the DNA Splicers has the numbers of the species, and the pack keeps its fusions.
    #[test]
    fn the_fusions_of_the_packs_are_written_with_their_numbers() {
        let folder = std::env::temp_dir().join(format!("gen6_fusions_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut library = Library::open(&sd).unwrap();
        for name in ["First", "Second"] {
            let mut pack = crate::Pack { id: name.into(), name: name.into(), version: "1".into(), ..crate::Pack::default() };
            pack.species.push(crate::pack::PackSpecies { name: name.into(), model: ModelRef::Native { native: 197 }, data: crate::pack::to_hex(&[0; 0x50]), moves: vec![], evolutions: vec![] });
            // The two packs fuse the same pair: the first one counts.
            pack.fusions.push(PackFusion { body: Ref::Game(197), parts: Ref::Game(38), fusion: Ref::key(name) });
            pack.fusions.push(PackFusion { body: Ref::key(name), parts: Ref::Game(6), fusion: Ref::Game(150) });
            pack.fusions.push(PackFusion { body: Ref::Game(1), parts: Ref::Game(2), fusion: Ref::key("Nobody") });
            library.install(pack).unwrap();
        }
        library.save(&sd).unwrap();
        assert_eq!(String::from_utf8(sd.read(FUSIONS_PATH).unwrap()).unwrap(), "# body,parts,fusion\n197,38,724\n724,6,150\n725,6,150\n");
        assert_eq!(Library::open(&sd).unwrap().packs[0].fusions.len(), 3);
        let wrong = crate::Pack { id: "x".into(), name: "x".into(), fusions: vec![PackFusion { body: Ref::Game(800), parts: Ref::Game(1), fusion: Ref::Game(2) }], ..crate::Pack::default() };
        assert!(wrong.check().is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod files_test {
    use super::*;
    use crate::pack::{FileKind, PackFile};

    /// A model that did not change is not made again. A model with another source, a file that another program changed or lost, and a
    /// new version of the studio make it again.
    #[test]
    fn a_model_that_did_not_change_is_kept() {
        let folder = std::env::temp_dir().join(format!("gen6_model_marks_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let pack_with = |byte: u8| {
            let mut pack = crate::Pack { id: "a".into(), name: "a".into(), version: "1".into(), ..crate::Pack::default() };
            pack.species.push(crate::pack::PackSpecies { name: "Alpha".into(), model: ModelRef::File { file: "Alpha".into() }, data: crate::pack::to_hex(&[0; 0x50]), moves: vec![], evolutions: vec![] });
            let path = folder.join(format!("{byte}.gen6pack"));
            pack.save_with_models(&path, &mut |_| Ok(vec![vec![byte; 20]; MODEL_FILES])).unwrap();
            crate::Pack::open(&path).unwrap()
        };
        let models = folder.join("model");
        // Writes the model at the file 9, and says if the files were written.
        let write = |pack: &Pack, maker: &str| {
            let before = size_and_date(&models.join("9.pc"));
            std::thread::sleep(std::time::Duration::from_millis(20));
            let files = ModelFolder::open(&models, maker.into()).unwrap();
            let is_known = files.old.models.contains_key(&9);
            files.write_model(9, pack, "Alpha", &mut Readers::default(), None).unwrap();
            assert_eq!(files.sizes.lock().unwrap().len(), MODEL_FILES);
            files.close(b"list", &[]).unwrap();
            (is_known, size_and_date(&models.join("9.pc")) != before)
        };
        let content = || std::fs::read(models.join("9.pc")).unwrap()[4..].to_vec();
        let (one, two) = (pack_with(1), pack_with(2));
        assert_eq!(write(&one, "v1"), (false, true));
        assert_eq!(write(&one, "v1"), (true, false), "nothing changed");
        assert_eq!(write(&two, "v1"), (true, true));
        assert_eq!(content(), [2; 20]);
        std::fs::write(models.join("9.pc"), b"other").unwrap();
        std::fs::remove_file(models.join("12.pc")).unwrap();
        assert_eq!(write(&two, "v1"), (true, true));
        assert_eq!(content(), [2; 20]);
        assert!(models.join("12.pc").is_file());
        assert_eq!(write(&two, "v2").0, false, "another version of the studio");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The musics and the characters of the packs go where the plugin reads them, a later pack wins, and a file that is turned
    /// off or that leaves goes away.
    #[test]
    fn the_files_of_the_packs_are_written_and_removed() {
        let folder = std::env::temp_dir().join(format!("gen6_pack_files_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sd")).unwrap();
        let sd = SdCard::open(folder.join("sd").to_str().unwrap()).unwrap();
        let file = |kind, target: &str, name: &str| PackFile { kind, target: target.into(), file: name.into(), label: String::new(), games: None };
        let mut a = crate::Pack { id: "a".into(), name: "a".into(), version: "1".into(), ..crate::Pack::default() };
        a.files = vec![file(FileKind::Music, "bgm_sg_bicycle.dspadpcm.bcstm", "bike.bcstm"), file(FileKind::Character, "172", "hero.bin")];
        a.file_data.insert("bike.bcstm".into(), b"music a".to_vec());
        a.file_data.insert("hero.bin".into(), b"model".to_vec());
        let mut b = crate::Pack { id: "b".into(), name: "b".into(), version: "1".into(), ..crate::Pack::default() };
        b.files = vec![file(FileKind::Music, "bgm_sg_bicycle.dspadpcm.bcstm", "other.bcstm")];
        b.file_data.insert("other.bcstm".into(), b"music b".to_vec());
        let (fa, fb) = (folder.join("a.gen6pack"), folder.join("b.gen6pack"));
        a.save(&fa).unwrap();
        b.save(&fb).unwrap();
        // The bytes come back from the pack file.
        assert_eq!(crate::Pack::open(&fa).unwrap().read_file("hero.bin").unwrap(), b"model");
        let mut library = Library::default();
        library.install(crate::Pack::open(&fa).unwrap()).unwrap();
        library.install(crate::Pack::open(&fb).unwrap()).unwrap();
        assert_eq!(library.write_files(&sd).unwrap(), 2);
        assert_eq!(sd.read("music/bgm_sg_bicycle.dspadpcm.bcstm").unwrap(), b"music b", "the later pack wins");
        assert_eq!(sd.read("overworld/model/172.bin").unwrap(), b"model");
        library.set_enabled("a", "file:hero.bin", false);
        library.remove("b").unwrap();
        assert_eq!(library.write_files(&sd).unwrap(), 1);
        assert_eq!(sd.read("music/bgm_sg_bicycle.dspadpcm.bcstm").unwrap(), b"music a");
        assert!(sd.read("overworld/model/172.bin").is_none(), "a file that is turned off goes away");
        // A wrong target is refused by the check of the pack.
        let mut wrong = crate::Pack { id: "w".into(), name: "w".into(), version: "1".into(), ..crate::Pack::default() };
        wrong.files = vec![file(FileKind::Music, "../x.bcstm", "x.bcstm")];
        assert_eq!(file(FileKind::TypeIcon, "9", "9.bclim").sd_path(), "type/icon/9.bclim");
        assert!(file(FileKind::TypeIcon, "9", "9.bclim").problem().is_none());
        assert!(file(FileKind::TypeIcon, "18", "18.bclim").problem().is_some());
        assert_eq!(file(FileKind::TypeIcon, "fr/9", "9.bclim").sd_path(), "type/icon/fr/9.bclim");
        assert!(file(FileKind::TypeIcon, "fr/9", "9.bclim").problem().is_none());
        for wrong in ["en/9", "xx/9", "../9", "fr/18", "fr/fr/9"] {
            assert!(file(FileKind::TypeIcon, wrong, "9.bclim").problem().is_some(), "{wrong}");
        }
        assert!(wrong.check().is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod texts_test {
    use super::*;
    use crate::pack::SpeciesExtras;
    use gen6_core::text::TextFile;

    /// The texts of a species of a pack go to the line of its number, in the file of the card or else in the file of the game, and
    /// a second call changes nothing.
    #[test]
    fn the_texts_of_a_species_are_written_at_its_number() {
        let folder = std::env::temp_dir().join(format!("gen6_pack_texts_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sd")).unwrap();
        let sd = SdCard::open(folder.join("sd").to_str().unwrap()).unwrap();
        let mut pack = crate::Pack { id: "t".into(), name: "t".into(), version: "1".into(), ..crate::Pack::default() };
        let mut extras = SpeciesExtras::default();
        extras.texts.entry("name".into()).or_default().insert("fr".into(), "Brindibou".into());
        extras.texts.entry("entry".into()).or_default().insert("en".into(), "A bird.
It hoots.".into());
        pack.extras.insert("Rowlet".into(), extras);
        pack.species.push(crate::pack::PackSpecies { name: "Rowlet".into(), model: ModelRef::Native { native: 25 }, data: crate::pack::to_hex(&[0; 0x50]), moves: vec![], evolutions: vec![] });
        let mut library = Library::default();
        library.install(pack).unwrap();
        let number = usize::from(library.number_of("Rowlet").unwrap());
        let game = |_: usize, _: usize| Ok(TextFile::with_empty_lines(10));
        assert_eq!(library.write_texts_from(&sd, &game).unwrap(), 3, "the name in French and the entry in two files");
        let read = |language: usize, file: usize| TextFile::from_bytes(&sd.read(&gen6_core::text::sd_path(language, file)).unwrap()).unwrap();
        assert_eq!(read(3, 98).text(number).as_deref(), Some("Brindibou"));
        assert_eq!(read(2, 6).text(number).as_deref(), Some("A bird.
It hoots."));
        assert_eq!(read(2, 7).text(number).as_deref(), Some("A bird.
It hoots."));
        assert_eq!(library.write_texts_from(&sd, &game).unwrap(), 0, "nothing changes the second time");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The cry of a species of a pack goes to the file of its place, and a second call changes nothing.
    #[test]
    fn the_cry_of_a_species_is_written_at_its_place() {
        let folder = std::env::temp_dir().join(format!("gen6_pack_cries_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sd")).unwrap();
        let sd = SdCard::open(folder.join("sd").to_str().unwrap()).unwrap();
        let mut pack = crate::Pack { id: "c".into(), name: "c".into(), version: "1".into(), ..crate::Pack::default() };
        pack.species.push(crate::pack::PackSpecies { name: "Type: Null".into(), model: ModelRef::Native { native: 25 }, data: crate::pack::to_hex(&[0; 0x50]), moves: vec![], evolutions: vec![] });
        pack.cry_files.insert(crate::pack::cry_key("Type: Null"), vec![1, 2, 3]);
        let mut library = Library::default();
        library.install(pack).unwrap();
        assert_eq!(library.write_cries(&sd).unwrap(), 1);
        assert_eq!(sd.read("species/cry/5000.bin").unwrap(), vec![1, 2, 3]);
        assert_eq!(library.write_cries(&sd).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The two pictures of a species of a pack go to the files of its place: the normal colors and the other colors.
    #[test]
    fn the_pictures_of_a_species_are_written_at_its_place() {
        let folder = std::env::temp_dir().join(format!("gen6_pack_pictures_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sd")).unwrap();
        let sd = SdCard::open(folder.join("sd").to_str().unwrap()).unwrap();
        let mut pack = crate::Pack { id: "p".into(), name: "p".into(), version: "1".into(), ..crate::Pack::default() };
        pack.species.push(crate::pack::PackSpecies { name: "Rowlet".into(), model: ModelRef::Native { native: 25 }, data: crate::pack::to_hex(&[0; 0x50]), moves: vec![], evolutions: vec![] });
        pack.picture_files.insert("rowlet".into(), vec![1]);
        pack.picture_files.insert("rowlet.shiny".into(), vec![2]);
        let mut library = Library::default();
        library.install(pack).unwrap();
        assert_eq!(library.write_pictures(&sd).unwrap(), 2);
        assert_eq!(sd.read("species/picture/2100.bin").unwrap(), vec![1]);
        assert_eq!(sd.read("species/picture/3108.bin").unwrap(), vec![2]);
        assert_eq!(library.write_pictures(&sd).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
