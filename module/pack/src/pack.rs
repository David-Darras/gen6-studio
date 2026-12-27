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

//! A species pack: the species and the forms that a user can install, in one `.gen6pack` file (a ZIP file).
//!
//! The file has one entry, `manifest.json`. It holds the description of the pack and all the data of its species and forms.
//! The name of a species is its key: two species with the same name cannot be installed together.
//!
//! The 3D models are in the pack too: a model is the 8 files of a model of the game (`models/<name>/0.pc` to `7.pc`). A species
//! or a form names its model, or says that it uses the model of a species of the game. Studio gives the model a place in the
//! model files of the plugin when it installs the pack.

use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

/// The number of files of a model.
pub const MODEL_FILES: usize = 8;

/// The size of the data of a species, in bytes (the file `species/data/<n>.bin` of the game).
pub const DATA_SIZE: usize = 0x50;

/// The most moves that a species of a pack learns by level. The plugin keeps this number of places.
pub const MAX_MOVES: usize = 24;

/// The most evolutions of a species.
pub const MAX_EVOLUTIONS: usize = 4;

/// The most characters in a name (the plugin keeps 24 places of 16 bits, with the zero at the end).
pub const MAX_NAME: usize = 23;

/// The file of the pack that holds everything.
pub const MANIFEST: &str = "manifest.json";

/// The folder of the pack that holds the cries (see [`Pack::cry_files`]).
pub const CRY_FOLDER: &str = "cries/";

/// The folder of the pack that holds the pictures of the Pokédex (see [`Pack::picture_files`]).
pub const PICTURE_FOLDER: &str = "pictures/";

/// The name of the file of the cry of a species: its name with the letters and digits only, in lower case.
pub fn cry_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

/// The name of the Pokédex picture of a form in `pictures/`: `<name>` for the normal colors, `<name>.shiny` for the other colors.
pub fn form_picture_key(species: &Ref, form: u16) -> String {
    match species {
        Ref::Game(number) => format!("form-{number}-{form}"),
        Ref::Key(name) => format!("form-{}-{form}", cry_key(name)),
    }
}

/// The folder of the pack that holds the pictures of the item icons (see [`PackItemIcon`]).
pub const ITEM_ICON_FOLDER: &str = "item_icons/";

/// The folder of the pack that has the files of the game that the pack replaces (see [`PackFile`]).
pub const FILE_FOLDER: &str = "files/";

/// A species: a species of the game (its number), or a species of a pack (its name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ref {
    /// A species of the game, by its number.
    Game(u16),
    /// A species of a pack, by its name.
    Key(String),
}

impl Ref {
    /// A reference to a species of a pack.
    pub fn key(name: &str) -> Ref {
        Ref::Key(name.to_string())
    }
}

/// Where the model of a species or a form comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ModelRef {
    /// The model of a species of the game, by its number.
    Native { native: u16 },
    /// A model of the pack: the folder `models/<file>` of the pack file.
    File { file: String },
}

/// A move that a species learns by level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub id: u16,
    pub level: u8,
}

/// An evolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evolution {
    /// The method (the numbers of the game: 4 is "Level Up").
    pub method: u8,
    /// The argument of the method (a level, an item...).
    pub arg: u16,
    /// What the species becomes.
    pub species: Ref,
}

/// A species that the game does not have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSpecies {
    /// The name in English. It is also the key of the species.
    pub name: String,
    /// The 3D model of the species.
    pub model: ModelRef,
    /// The 80 bytes of data of the species, as hexadecimal text.
    pub data: String,
    pub moves: Vec<Move>,
    pub evolutions: Vec<Evolution>,
}

/// What a pack adds to a species besides its data: the texts in each language, the egg moves and the notes about what the game
/// cannot have yet. The key of the species is its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeciesExtras {
    /// The texts: the field (`name`, `category` or `entry`), then the language (`ja`, `ja_kanji`, `en`, `fr`, `it`, `de`, `es`, `ko`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub texts: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// The egg moves, by move number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub egg_moves: Vec<u16>,
    /// What the species has in the games that made it and that this game does not have yet (a move, an ability, a machine). The
    /// pack leaves it out and says so here, so that it can be added later.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// The gender of a Pokémon, for a form that is bound to one gender (see [`PackForm::gender`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
    Male,
    Female,
}

impl Gender {
    /// The word that the menus and the name of the form use.
    pub fn label(self) -> &'static str {
        match self {
            Gender::Male => "Male",
            Gender::Female => "Female",
        }
    }
}

/// A form of a species, with its own data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackForm {
    /// The species that has the form.
    pub species: Ref,
    /// The number of the form among the forms of the species (the game counts the normal form as 0).
    pub form: u16,
    /// The name of the form, for the menus. Can be empty.
    #[serde(default)]
    pub name: String,
    /// The 3D model of the form. Without one, the form shows the model that the game has for it.
    ///
    /// For a form of a species of the game, a model of the pack (`file`) is a new slot at the end of the list of the models of
    /// that species. For a form of a species of a pack, it is a slot of a carrier species.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelRef>,
    /// The second model of a form of a species of the game that has two models for the form (for example a female model):
    /// the slot after `model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub female_model: Option<ModelRef>,
    /// The 80 bytes of data of the form, as hexadecimal text.
    pub data: String,
    /// What lets a Pokémon of the species change into this form in a battle, like a Mega Evolution. Without it, the form gets the item of its
    /// rank among the forms of its species: the Life Orb, the Choice Band, the Choice Specs, the Choice Scarf (the rule of the first packs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mega: Option<crate::table::MegaCondition>,
    /// The gender that the form belongs to. A form with a gender is the data (stats, types, abilities...), the model, the icon and the
    /// picture of the Pokémon of that gender, next to the normal form 0 that the other gender keeps. Without a gender, the form is a form of
    /// its own, like Rotom-Heat. A species has at most one form for each gender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gender: Option<Gender>,
    /// The moves that the form learns by level, when they are not the moves of its species.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<Move>,
    /// The games that get the form, when the other games have it already (see [`Pack::for_this_game`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub games: Option<PackGames>,
    /// True for a form that is not offered any more, because it looks like another form of the species. It keeps its number, its data and
    /// its model: a Pokémon of a save can have it, and the game finds the forms after it by their place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retired: bool,
}

/// A model that replaces one of the models of a species of the game: the slot `slot` of its list of models (0 is the normal model).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelReplacement {
    pub species: u16,
    pub slot: u8,
    /// The name of the model in the pack (the folder `models/<model>`).
    pub model: String,
}

/// The icon of a species or of a form: a picture of 40 × 30 pixels, the file `icons/<file>.png` of the pack.
///
/// With `game_file` the picture replaces that file of the icons of the game (a species of the game). Without it, the icon is for
/// a species of the pack: Studio gives it a file of its own and tells the plugin in the table of the icons. Only the form 0 of a
/// species of a pack has an icon for now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackIcon {
    pub species: Ref,
    #[serde(default)]
    pub form: u16,
    /// The name of the picture: the file `icons/<file>.png`.
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_file: Option<u16>,
    /// The name that Studio shows, for example `Venusaur (Mega)`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

impl PackIcon {
    /// The key of the icon for the choices of the user (see `Library::is_enabled`).
    pub fn key(&self) -> String {
        format!("icon:{}", self.file)
    }
}

/// The icon of an item: a picture of 30 × 30 pixels, the file `item_icons/<file>.png` of the pack. It replaces the file
/// `game_file` of the item icons of the game (the archive 92): all the items that use this file show the new picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackItemIcon {
    pub game_file: u16,
    /// The name of the picture: the file `item_icons/<file>.png`.
    pub file: String,
    /// The name that Studio shows, for example `Leftovers (SV)`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

impl PackItemIcon {
    /// The key of the icon for the choices of the user (see `Library::is_enabled`).
    pub fn key(&self) -> String {
        format!("item_icon:{}", self.file)
    }
}

/// What a file of the game is: where the plugin reads the file that replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// A music or a jingle: a stream file of the folder `sound` of the game (`bgm_sg_c_01.dspadpcm.bcstm`). The plugin plays the
    /// file `music/<name>` of the SD card in place of it.
    Music,
    /// The overworld model of a character: a pack of the archive 21 (its number). The plugin gives the file
    /// `overworld/model/<number>.bin` of the SD card in place of it (compressed like the archive).
    Character,
    /// A file of a battle model of a trainer of X and Y: a new file of the archive 133 (its number, 75 and after),
    /// `trainer/xy_model/<number>.bin`.
    TrainerModel,
    /// The introduction of a trainer of X and Y: a new file of the archive of the battle animations (34),
    /// `trainer/xy_sequence/<number>.bin`.
    TrainerIntro,
    /// The layout of the introductions of X and Y: a new file of the archive 33, `trainer/xy_layout/<number>.bin`.
    TrainerLayout,
    /// A piece of a battle background of X and Y: a new file of the archive 136, `battle/xy_background/<number>.bin`.
    Background,
    /// The pieces that the menu of the plugin offers for one kind of piece (G ground, F far ground, B background, O plate):
    /// `battle/xy_background/choices_<kind>.bin`.
    BackgroundChoices,
    /// A list of names for the menus of the plugin: `names/<name>.bin` (the plugin reads this folder before its own).
    NameList,
    /// A new item of X and Y: its data `item/custom/<id>.bin` or its picture `item/custom/<id>.bclim`, with the ids from
    /// [`FIRST_PACK_ITEM`] (the ids below stay free for the items that the user makes).
    NewItem,
    /// The icon of a type of the game: a picture of 50 x 20 pixels. The target `<number>` (0 to 17) is the English icon,
    /// `type/icon/<number>.bclim`, which a language without an icon of its own shows too. The target `<language>/<number>` is the
    /// icon of a language (the folder of the language, as `fr`), `type/icon/<language>/<number>.bclim`.
    TypeIcon,
}

/// The first id that a pack gives to a new item: the new items have the ids 900 to 995, and the Item page takes the first free one.
pub const FIRST_PACK_ITEM: u16 = 915;

/// The number of types of the game: the numbers of the icons that a pack can replace.
pub const GAME_TYPE_COUNT: u8 = 18;

impl FileKind {
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Music => "Music",
            FileKind::Character => "Character",
            FileKind::TrainerModel => "Battle model",
            FileKind::TrainerIntro => "Battle intro",
            FileKind::TrainerLayout => "Intro layout",
            FileKind::Background => "Background",
            FileKind::BackgroundChoices => "Background list",
            FileKind::NameList => "Names",
            FileKind::NewItem => "New item",
            FileKind::TypeIcon => "Type icon",
        }
    }
}

/// A file of the game that the pack replaces: the file `files/<file>` of the pack goes on the SD card where the plugin reads it in
/// place of the file `target` of the game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFile {
    pub kind: FileKind,
    /// The file of the game: the name of a stream file for a music, the number of a pack of the archive 21 for a character.
    pub target: String,
    /// The name of the file in the pack: `files/<file>`.
    pub file: String,
    /// The name that Studio shows, for example `Bicycle (X and Y)`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The games that get the file, when the other games have it already (see [`Pack::for_this_game`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub games: Option<PackGames>,
}

impl PackFile {
    /// The key of the file for the choices of the user (see `Library::is_enabled`).
    pub fn key(&self) -> String {
        format!("file:{}", self.file)
    }

    /// The place of the file on the SD card, in the folder of Studio.
    pub fn sd_path(&self) -> String {
        match self.kind {
            FileKind::Music => format!("music/{}", self.target),
            FileKind::Character => format!("overworld/model/{}.bin", self.target),
            FileKind::TrainerModel => format!("trainer/xy_model/{}.bin", self.target),
            FileKind::TrainerIntro => format!("trainer/xy_sequence/{}.bin", self.target),
            FileKind::TrainerLayout => format!("trainer/xy_layout/{}.bin", self.target),
            FileKind::Background => format!("battle/xy_background/{}.bin", self.target),
            FileKind::BackgroundChoices => format!("battle/xy_background/choices_{}.bin", self.target),
            FileKind::NameList => format!("names/{}.bin", self.target),
            FileKind::NewItem => format!("item/custom/{}", self.target),
            FileKind::TypeIcon => format!("type/icon/{}.bclim", self.target),
        }
    }

    /// What is wrong with the file, or `None`.
    pub fn problem(&self) -> Option<String> {
        let plain = |text: &str| !text.is_empty() && text.chars().count() <= 80 && !text.chars().any(|c| c == '/' || c == '\\' || c == ':' || c.is_control()) && !text.contains("..");
        if !plain(&self.file) {
            return Some(format!("The file '{}' has a wrong name.", self.file));
        }
        let target_ok = match self.kind {
            FileKind::NewItem => self.target.strip_suffix(".bin").or_else(|| self.target.strip_suffix(".bclim")).and_then(|id| id.parse::<u16>().ok()).is_some_and(|id| (FIRST_PACK_ITEM..=gen6_core::custom_item::LAST_ID as u16).contains(&id)),
            FileKind::Music => plain(&self.target) && self.target.ends_with(".bcstm"),
            FileKind::TypeIcon => is_type_icon_target(&self.target),
            FileKind::Character | FileKind::TrainerModel | FileKind::TrainerIntro | FileKind::TrainerLayout | FileKind::Background => self.target.parse::<u16>().is_ok(),
            FileKind::BackgroundChoices => ["G", "F", "B", "O"].contains(&self.target.as_str()),
            FileKind::NameList => !self.target.is_empty() && self.target.len() <= 40 && self.target.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
        };
        (!target_ok).then(|| format!("The file '{}' replaces '{}': this is not a file of the game.", self.file, self.target))
    }
}

/// True for `<number>` of a type of the game, or `<language>/<number>` with a language that has a folder of its own (English
/// has none: its icons are the ones without a folder).
fn is_type_icon_target(target: &str) -> bool {
    let (folder, number) = match target.split_once('/') {
        Some((folder, number)) => (Some(folder), number),
        None => (None, target),
    };
    let folder_ok = folder.is_none_or(|folder| folder != "en" && gen6_core::text::LANGUAGES.iter().any(|language| language.folder == folder));
    folder_ok && number.parse::<u8>().is_ok_and(|id| id < GAME_TYPE_COUNT)
}

/// The games that a pack, a form or a file is for, when it is not for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackGames {
    /// X and Y: content that Omega Ruby and Alpha Sapphire have already.
    Xy,
}

/// Two Pokémon that the DNA Splicers fuse in the game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFusion {
    /// The Pokémon that the player uses the item on. It becomes the fusion.
    pub body: Ref,
    /// The Pokémon that the player selects next.
    pub parts: Ref,
    /// The species that the two make.
    pub fusion: Ref,
}

/// The description of a pack and its content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pack {
    /// A short name without spaces that tells the pack apart, for example `gen7`.
    pub id: String,
    /// The name that Studio shows.
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    /// The credit of the models and of the data: Studio shows it before the installation.
    #[serde(default)]
    pub credit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub games: Option<PackGames>,
    /// The ids of the packs whose content is in this one: its installation removes them, and their species and forms keep their numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<String>,
    #[serde(default)]
    pub species: Vec<PackSpecies>,
    #[serde(default)]
    pub forms: Vec<PackForm>,
    /// The fusions that the player makes with the DNA Splicers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fusions: Vec<PackFusion>,
    /// The texts, the egg moves and the notes of the species, by the name of the species.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub extras: std::collections::BTreeMap<String, SpeciesExtras>,
    /// Models that no species and no form uses now, and that the pack keeps: the original of a model that the user replaced by an
    /// imported one, so that the original can come back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_models: Vec<String>,
    /// For each model that the user made for a species or a form that showed a model of the game (a new species, for example): the
    /// name of the model, and the species of the game that gave the first model, so that it can come back.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub borrowed_models: std::collections::BTreeMap<String, u16>,
    /// The models of the species of the game that this pack replaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replacements: Vec<ModelReplacement>,
    /// The icons of the species and of the forms of the pack. The pictures are in `icon_files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<PackIcon>,
    /// The pictures of the icons by name (PNG files of 40 × 30 pixels), read from the pack file.
    #[serde(skip)]
    pub icon_files: std::collections::BTreeMap<String, Vec<u8>>,
    /// The icons of the items of the game that the pack replaces. The pictures are in `item_icon_files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_icons: Vec<PackItemIcon>,
    /// The cries of the species of the pack, by [`cry_key`] of the name: the wave archive that the plugin plays (see `gen6_cry`),
    /// read from the pack file. They are in the folder `cries/` of the file.
    #[serde(skip)]
    pub cry_files: std::collections::BTreeMap<String, Vec<u8>>,
    /// The pictures of the Pokédex of the species of the pack, by [`cry_key`] of the name, and `<key>.shiny` for the other colors: the
    /// files that the game reads (compressed), read from the pack file. They are in the folder `pictures/`.
    #[serde(skip)]
    pub picture_files: std::collections::BTreeMap<String, Vec<u8>>,
    /// The pictures of the item icons by name (PNG files of 30 × 30 pixels), read from the pack file.
    #[serde(skip)]
    pub item_icon_files: std::collections::BTreeMap<String, Vec<u8>>,
    /// The files of the game that the pack replaces (musics, characters). The bytes are read from the pack file when they are
    /// needed (see [`Pack::read_file`]), or are in `file_data` for a pack that is made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PackFile>,
    /// The bytes of the files of a pack that is made, by name: [`Pack::write_zip`] writes them.
    #[serde(skip)]
    pub file_data: std::collections::BTreeMap<String, Vec<u8>>,
    /// The file that the pack was read from: the models are read from it when they are needed.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

/// The bytes of a text of hexadecimal digits.
pub fn from_hex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err("The hexadecimal text has an odd number of digits.".into());
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).map_err(|_| format!("'{}' is not a hexadecimal number.", &text[at..at + 2]))).collect()
}

/// The hexadecimal text of some bytes.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl PackSpecies {
    /// The 80 bytes of data.
    pub fn data_bytes(&self) -> Result<Vec<u8>, String> {
        let bytes = from_hex(&self.data).map_err(|e| format!("{}: {e}", self.name))?;
        if bytes.len() != DATA_SIZE {
            return Err(format!("{}: the data has {} bytes, not {DATA_SIZE}.", self.name, bytes.len()));
        }
        Ok(bytes)
    }
}

impl PackForm {
    /// The 80 bytes of data.
    pub fn data_bytes(&self) -> Result<Vec<u8>, String> {
        let bytes = from_hex(&self.data).map_err(|e| format!("form {} of {:?}: {e}", self.form, self.species))?;
        if bytes.len() != DATA_SIZE {
            return Err(format!("form {} of {:?}: the data has {} bytes, not {DATA_SIZE}.", self.form, self.species, bytes.len()));
        }
        Ok(bytes)
    }
}

/// Writes the files of a model, compressed. That is slow, so the files are compressed at the same time, and a file that `old` has already
/// compressed with the same bytes is copied.
fn write_model<W: Write + Seek, R: Read + Seek>(zip: &mut zip::ZipWriter<W>, mut old: Option<&mut zip::ZipArchive<R>>, name: &str, files: &[Vec<u8>]) -> Result<(), String> {
    let path = |place: usize| format!("models/{name}/{place}.pc");
    let is_kept: Vec<bool> = files
        .iter()
        .enumerate()
        .map(|(place, bytes)| {
            let Some(Ok(file)) = old.as_mut().map(|old| old.by_name(&path(place))) else { return false };
            file.compression() == zip::CompressionMethod::Xz && file.size() == bytes.len() as u64 && file.crc32() == crc32fast::hash(bytes)
        })
        .collect();
    let made: Vec<Option<Result<Vec<u8>, String>>> = std::thread::scope(|scope| {
        let work: Vec<_> = files.iter().zip(&is_kept).enumerate().map(|(place, (bytes, &kept))| (!kept).then(|| scope.spawn(move || compressed(&path(place), bytes)))).collect();
        work.into_iter().map(|one| one.map(|w| w.join().unwrap_or_else(|_| Err("The compression of a model stopped.".into())))).collect()
    });
    for (place, one) in made.into_iter().enumerate() {
        match (one, old.as_mut()) {
            (Some(bytes), _) => {
                let mut single = zip::ZipArchive::new(std::io::Cursor::new(bytes?)).map_err(|e| e.to_string())?;
                zip.raw_copy_file(single.by_index_raw(0).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            }
            (None, Some(old)) => {
                let index = old.index_for_name(&path(place)).ok_or("A model left its pack.")?;
                zip.raw_copy_file(old.by_index_raw(index).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            }
            (None, None) => return Err(format!("The model '{name}' has no file {place}.")),
        }
    }
    Ok(())
}

/// A ZIP file with one file in it, compressed as much as possible.
fn compressed(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Xz);
    zip.start_file(name, options).map_err(|e| e.to_string())?;
    zip.write_all(bytes).map_err(|e| e.to_string())?;
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

/// A pack that is open to read its models.
pub struct ModelReader<'a> {
    id: &'a str,
    zip: zip::ZipArchive<std::io::BufReader<std::fs::File>>,
}

impl ModelReader<'_> {
    /// What the list of the pack says of the files of a model (their checksums and their sizes): it changes when the model changes. The
    /// files are not read. Nothing when a file is missing.
    pub fn mark(&mut self, name: &str) -> Option<String> {
        use std::fmt::Write;
        let mut mark = String::new();
        for place in 0..MODEL_FILES {
            let file = self.zip.by_name(&format!("models/{name}/{place}.pc")).ok()?;
            write!(mark, "{:08x}{:x}.", file.crc32(), file.size()).ok()?;
        }
        Some(mark)
    }

    /// The files of a model.
    pub fn read(&mut self, name: &str) -> Result<Vec<Vec<u8>>, String> {
        (0..MODEL_FILES)
            .map(|place| {
                let mut bytes = Vec::new();
                self.zip
                    .by_name(&format!("models/{name}/{place}.pc"))
                    .map_err(|_| format!("The pack '{}' has no file {place} for the model '{name}'.", self.id))?
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                Ok(bytes)
            })
            .collect()
    }
}

impl PackGames {
    /// True when the content is for the game that Studio edits. Without a value it is for all the games.
    pub fn fits(games: Option<PackGames>) -> bool {
        match games {
            Some(PackGames::Xy) => gen6_core::game::Game::current().is_x_y(),
            None => true,
        }
    }
}

impl Pack {
    /// The pack without the forms and the files that the game of the user has already.
    pub fn for_this_game(mut self) -> Pack {
        self.forms.retain(|form| PackGames::fits(form.games));
        self.files.retain(|file| PackGames::fits(file.games));
        self
    }

    /// All the models that the species and the forms name, in the order of use.
    pub fn model_refs(&self) -> Vec<&ModelRef> {
        self.species.iter().map(|s| &s.model).chain(self.forms.iter().flat_map(|f| f.model.iter().chain(f.female_model.iter()))).collect()
    }

    /// True for a form that adds models to the list of a species of the game (not to a carrier species).
    pub fn extends_game_species(form: &PackForm) -> bool {
        matches!((&form.species, &form.model), (Ref::Game(_), Some(ModelRef::File { .. })))
    }

    /// The models that use the slots of the carrier species: the models of the species and of the forms of the species of
    /// packs, each one once, in the order of use.
    pub fn carrier_model_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let refs = self.species.iter().map(|s| &s.model).chain(self.forms.iter().filter(|f| !Pack::extends_game_species(f)).flat_map(|f| f.model.iter()));
        for model in refs {
            if let ModelRef::File { file } = model {
                if !names.contains(file) {
                    names.push(file.clone());
                }
            }
        }
        names
    }

    /// The names of the models of the pack (the folders of `models/`), each one once, in the order of use.
    pub fn model_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for model in self.model_refs() {
            if let ModelRef::File { file } = model {
                if !names.contains(file) {
                    names.push(file.clone());
                }
            }
        }
        for kept in self.kept_models.iter().chain(self.replacements.iter().map(|r| &r.model)) {
            if !names.contains(kept) {
                names.push(kept.clone());
            }
        }
        names
    }

    /// The names of the species of other packs that this pack uses (in evolutions and forms).
    pub fn needed_names(&self) -> Vec<String> {
        let own: std::collections::HashSet<&str> = self.species.iter().map(|s| s.name.as_str()).collect();
        let mut found = Vec::new();
        let refs = self.species.iter().flat_map(|s| s.evolutions.iter().map(|e| &e.species)).chain(self.forms.iter().map(|f| &f.species));
        for reference in refs {
            if let Ref::Key(name) = reference {
                if !own.contains(name.as_str()) && !found.contains(name) {
                    found.push(name.clone());
                }
            }
        }
        found
    }

    /// Checks everything that can be checked inside the pack: the sizes, the names, the references.
    pub fn check(&self) -> Result<(), String> {
        if self.id.is_empty() || self.id.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            return Err("The id of the pack must have letters, digits, '-' or '_'.".into());
        }
        for (name, extras) in &self.extras {
            if !self.species.iter().any(|s| &s.name == name) {
                return Err(format!("The extra data names the species '{name}', which the pack does not have."));
            }
            for field in extras.texts.keys() {
                if !["name", "category", "entry"].contains(&field.as_str()) {
                    return Err(format!("The species '{name}' has a text '{field}', which is not a text of a species."));
                }
            }
        }
        for icon in &self.icons {
            if icon.file.is_empty() || icon.file.chars().count() > 60 || icon.file.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
                return Err(format!("The icon file '{}' has a wrong name.", icon.file));
            }
        }
        let mut item_files = std::collections::HashSet::new();
        for icon in &self.item_icons {
            if icon.file.is_empty() || icon.file.chars().count() > 60 || icon.file.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
                return Err(format!("The item icon file '{}' has a wrong name.", icon.file));
            }
            if !item_files.insert(icon.game_file) {
                return Err(format!("The item icon file {} of the game is two times in the pack.", icon.game_file));
            }
        }
        let mut files = std::collections::HashSet::new();
        let mut targets = std::collections::HashSet::new();
        for file in &self.files {
            if let Some(problem) = file.problem() {
                return Err(problem);
            }
            if !files.insert(file.file.as_str()) {
                return Err(format!("The file '{}' is two times in the pack.", file.file));
            }
            if !targets.insert(file.sd_path()) {
                return Err(format!("Two files of the pack replace '{}'.", file.target));
            }
        }
        let mut names = std::collections::HashSet::new();
        for species in &self.species {
            if species.name.is_empty() || species.name.chars().count() > MAX_NAME {
                return Err(format!("The name '{}' must have 1 to {MAX_NAME} characters.", species.name));
            }
            if species.name.parse::<u16>().is_ok() {
                return Err(format!("The name '{}' is a number: a name cannot be a number.", species.name));
            }
            if !names.insert(species.name.as_str()) {
                return Err(format!("The species '{}' is two times in the pack.", species.name));
            }
            species.data_bytes()?;
            if species.moves.len() > MAX_MOVES {
                return Err(format!("{}: {} moves, {MAX_MOVES} at most.", species.name, species.moves.len()));
            }
            if species.evolutions.len() > MAX_EVOLUTIONS {
                return Err(format!("{}: {} evolutions, {MAX_EVOLUTIONS} at most.", species.name, species.evolutions.len()));
            }
        }
        for model in self.model_refs() {
            match model {
                ModelRef::Native { native } if !(1..=721).contains(native) => return Err(format!("The model of the species {native} is not a model of the game.")),
                ModelRef::File { file } if file.is_empty() || file.chars().count() > 60 || file.chars().any(|c| c == '/' || c == '\\' || c.is_control()) => {
                    return Err(format!("The name of the model '{file}' must have 1 to 60 characters, without slashes."));
                }
                _ => {}
            }
        }
        if let Some(native) = self.borrowed_models.values().find(|native| !(1..=721).contains(*native)) {
            return Err(format!("The model of the species {native} is not a model of the game."));
        }
        // A name may belong to a species of another pack: the installation looks for it. A number must be a species of the game.
        let known = |reference: &Ref| match reference {
            Ref::Game(number) => (1..=721).contains(number),
            Ref::Key(_) => true,
        };
        for species in &self.species {
            for evolution in &species.evolutions {
                if !known(&evolution.species) {
                    return Err(format!("{}: the evolution goes to {:?}, which is not a species of the game.", species.name, evolution.species));
                }
            }
        }
        for fusion in &self.fusions {
            if let Some(wrong) = [&fusion.body, &fusion.parts, &fusion.fusion].into_iter().find(|r| !known(r)) {
                return Err(format!("A fusion uses {wrong:?}, which is not a species of the game."));
            }
        }
        for form in &self.forms {
            if !known(&form.species) {
                return Err(format!("A form belongs to {:?}, which is not a species of the game.", form.species));
            }
            form.data_bytes()?;
            if form.female_model.is_some() && !Pack::extends_game_species(form) {
                return Err(format!("The form {} of {:?} has a second model: only a form of a species of the game with a model of the pack can have one.", form.form, form.species));
            }
            if form.gender.is_some() && self.forms.iter().filter(|other| other.species == form.species && other.gender == form.gender).count() > 1 {
                return Err(format!("{:?} has two forms for the same gender.", form.species));
            }
            if matches!(form.female_model, Some(ModelRef::Native { .. })) {
                return Err(format!("The second model of the form {} of {:?} must be a model of the pack.", form.form, form.species));
            }
        }
        Ok(())
    }

    /// The text of `manifest.json`.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Reads the text of `manifest.json` and checks the pack.
    pub fn from_json(text: &str) -> Result<Pack, String> {
        let pack: Pack = serde_json::from_str(text).map_err(|e| format!("manifest.json: {e}"))?;
        pack.check()?;
        Ok(pack)
    }

    /// The bytes of a `.gen6pack` file without models. Only a pack that has no model of its own can be written like this.
    pub fn to_zip(&self) -> Result<Vec<u8>, String> {
        let mut out = std::io::Cursor::new(Vec::new());
        self.write_zip(&mut out, &mut |name| Err(format!("The model '{name}' has no files.")))?;
        Ok(out.into_inner())
    }

    /// Writes the pack as a ZIP file. `model` gives the 8 files of a model of the pack by its name.
    pub fn write_zip<W: Write + Seek>(&self, writer: W, model: &mut dyn FnMut(&str) -> Result<Vec<Vec<u8>>, String>) -> Result<(), String> {
        let mut zip = zip::ZipWriter::new(writer);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
        zip.start_file(MANIFEST, options).map_err(|e| e.to_string())?;
        zip.write_all(self.to_json()?.as_bytes()).map_err(|e| e.to_string())?;
        // The file that the pack was read from: a model that did not change is copied from it as it is.
        let mut old = self.file.as_ref().and_then(|path| std::fs::File::open(path).ok()).and_then(|file| zip::ZipArchive::new(std::io::BufReader::new(file)).ok());
        for name in self.model_names() {
            let files = model(&name)?;
            if files.len() != MODEL_FILES {
                return Err(format!("The model '{name}' has {} files, not {MODEL_FILES}.", files.len()));
            }
            write_model(&mut zip, old.as_mut(), &name, &files)?;
        }
        // The PNG pictures do not shrink: they are stored.
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
        for (name, bytes) in &self.icon_files {
            zip.start_file(format!("icons/{name}.png"), stored).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        for (name, bytes) in &self.picture_files {
            zip.start_file(format!("{PICTURE_FOLDER}{name}.bin"), options).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        for (name, bytes) in &self.cry_files {
            zip.start_file(format!("{CRY_FOLDER}{name}.bin"), options).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        for (name, bytes) in &self.item_icon_files {
            zip.start_file(format!("{ITEM_ICON_FOLDER}{name}.png"), stored).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        for file in &self.files {
            let bytes = self.file_data.get(&file.file).ok_or_else(|| format!("The file '{}' has no bytes.", file.file))?;
            // Musics and models do not shrink: they are stored.
            let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
            zip.start_file(format!("{FILE_FOLDER}{}", file.file), stored).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Reads the bytes of a `.gen6pack` file (the manifest only).
    pub fn from_zip(bytes: &[u8]) -> Result<Pack, String> {
        Pack::read_manifest(std::io::Cursor::new(bytes))
    }

    fn read_manifest<R: Read + Seek>(reader: R) -> Result<Pack, String> {
        let mut zip = zip::ZipArchive::new(reader).map_err(|e| format!("This is not a pack: {e}"))?;
        let mut text = String::new();
        zip.by_name(MANIFEST).map_err(|_| format!("This pack has no {MANIFEST}."))?.read_to_string(&mut text).map_err(|e| e.to_string())?;
        let mut pack = Pack::from_json(&text)?;
        // The pictures of the icons are small: they stay in memory.
        let names: Vec<String> = zip.file_names().filter(|n| n.starts_with("icons/") && n.ends_with(".png")).map(str::to_string).collect();
        for name in names {
            let mut bytes = Vec::new();
            zip.by_name(&name).map_err(|e| e.to_string())?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            pack.icon_files.insert(name["icons/".len()..name.len() - ".png".len()].to_string(), bytes);
        }
        let names: Vec<String> = zip.file_names().filter(|n| n.starts_with(PICTURE_FOLDER) && n.ends_with(".bin")).map(str::to_string).collect();
        for name in names {
            let mut bytes = Vec::new();
            zip.by_name(&name).map_err(|e| e.to_string())?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            pack.picture_files.insert(name[PICTURE_FOLDER.len()..name.len() - ".bin".len()].to_string(), bytes);
        }
        let names: Vec<String> = zip.file_names().filter(|n| n.starts_with(CRY_FOLDER) && n.ends_with(".bin")).map(str::to_string).collect();
        for name in names {
            let mut bytes = Vec::new();
            zip.by_name(&name).map_err(|e| e.to_string())?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            pack.cry_files.insert(name[CRY_FOLDER.len()..name.len() - ".bin".len()].to_string(), bytes);
        }
        let names: Vec<String> = zip.file_names().filter(|n| n.starts_with(ITEM_ICON_FOLDER) && n.ends_with(".png")).map(str::to_string).collect();
        for name in names {
            let mut bytes = Vec::new();
            zip.by_name(&name).map_err(|e| e.to_string())?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            pack.item_icon_files.insert(name[ITEM_ICON_FOLDER.len()..name.len() - ".png".len()].to_string(), bytes);
        }
        Ok(pack)
    }

    /// Writes a pack without models in a file.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_zip()?).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes the pack in a file, with its models. `model` gives the 8 files of a model by its name.
    pub fn save_with_models(&self, path: &Path, model: &mut dyn FnMut(&str) -> Result<Vec<Vec<u8>>, String>) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.write_zip(std::io::BufWriter::new(file), model)
    }

    /// Opens a pack file: reads the manifest and remembers the file, for the models.
    pub fn open(path: &Path) -> Result<Pack, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut pack = Pack::read_manifest(std::io::BufReader::new(file))?;
        pack.file = Some(path.to_path_buf());
        Ok(pack)
    }

    /// The bytes of a file of the game that the pack replaces (see [`PackFile`]): from `file_data`, else from the pack file.
    pub fn read_file(&self, name: &str) -> Result<Vec<u8>, String> {
        if let Some(bytes) = self.file_data.get(name) {
            return Ok(bytes.clone());
        }
        let path = self.file.as_ref().ok_or_else(|| format!("The pack '{}' was not read from a file.", self.id))?;
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        zip.by_name(&format!("{FILE_FOLDER}{name}")).map_err(|_| format!("The pack '{}' has no file '{name}'.", self.id))?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    /// Reads the 8 files of a model of the pack from the pack file.
    pub fn read_model(&self, name: &str) -> Result<Vec<Vec<u8>>, String> {
        self.model_reader()?.read(name)
    }

    /// A reader of the models for a loop: the file is opened at the first model that is asked for, then stays open.
    pub fn models(&self) -> impl FnMut(&str) -> Result<Vec<Vec<u8>>, String> + '_ {
        let mut reader = None;
        move |name| {
            if reader.is_none() {
                reader = Some(self.model_reader()?);
            }
            reader.as_mut().map_or_else(|| Err("The pack is not open.".to_string()), |reader| reader.read(name))
        }
    }

    /// Opens the file of the pack to read several models: the list of a big pack takes time to read, so it is read once.
    pub fn model_reader(&self) -> Result<ModelReader<'_>, String> {
        let path = self.file.as_ref().ok_or_else(|| format!("The pack '{}' was not read from a file.", self.id))?;
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
        Ok(ModelReader { id: &self.id, zip })
    }
}
