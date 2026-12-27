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

//! Makes the pack for X and Y with the forms of Omega Ruby and Alpha Sapphire, from the dump of one of these two games.
//! The models stay as the game has them: the installation of the pack writes them in the form of X and Y. The Mega Stones that X
//! and Y do not have come as new items, with their data, texts and pictures.
//!
//! Usage: `make_oras_forms_pack <folder of the romfs of Omega Ruby or Alpha Sapphire> <output file>`

use gen6_core::{game::Game, text, text::TextFile, Clim, Dump, Garc};
use gen6_pack::pack::{FileKind, ModelRef, Pack, PackFile, PackForm, PackGames, PackIcon, Ref, FIRST_PACK_ITEM, MODEL_FILES};
use gen6_pack::table::MegaCondition;

const DATA_ARCHIVE: usize = 195;
const ICON_ARCHIVE: usize = 91;
const MODEL_ARCHIVE: usize = 8;
const ITEM_ARCHIVE: usize = 197;
/// The texts of the items: the name and the description.
const ITEM_TEXTS: [usize; 2] = [116, 117];
/// The items of X and Y that two Primal forms, Latias and Latios take. Rayquaza needs a move that X and Y do not have: its Mega
/// Evolution takes the Life Orb.
const GAME_ITEMS: &[(u16, u16)] = &[(380, 684), (381, 685), (382, 535), (383, 534), (384, 270)];
/// The species and its Mega Stone, for the stones that X and Y do not have.
const NEW_STONES: &[(u16, u16)] = &[(15, 770), (18, 762), (80, 760), (208, 761), (254, 753), (260, 752), (302, 754), (319, 759), (323, 767), (334, 755), (362, 763), (373, 769), (376, 758), (428, 768), (475, 756), (531, 757), (719, 764)];
/// Where the data of a species has the number of the file of its first form.
const FIRST_FORM_FILE: usize = 0x1C;
/// Where the data of a species has its three abilities.
const ABILITIES: std::ops::Range<usize> = 0x18..0x1B;

/// The abilities that X and Y do not have, and the ones that take their place: Drizzle for Primordial Sea, Drought for
/// Desolate Land, Air Lock for Delta Stream.
const OTHER_ABILITIES: &[(u8, u8)] = &[(189, 2), (190, 70), (191, 76)];

struct Species {
    number: u16,
    name: &'static str,
    /// The name of each new form, and the file of its icon.
    forms: &'static [(&'static str, u16)],
    mega: bool,
}

const fn mega(number: u16, name: &'static str, forms: &'static [(&'static str, u16)]) -> Species {
    Species { number, name, forms, mega: true }
}

const SPECIES: &[Species] = &[
    mega(15, "Beedrill", &[("Mega", 19)]),
    mega(18, "Pidgeot", &[("Mega", 23)]),
    Species { number: 25, name: "Pikachu", forms: &[("Rock Star", 39), ("Belle", 31), ("Pop Star", 35), ("Ph.D.", 33), ("Libre", 38), ("Cosplay", 34)], mega: false },
    mega(80, "Slowbro", &[("Mega", 101)]),
    mega(208, "Steelix", &[("Mega", 290)]),
    mega(254, "Sceptile", &[("Mega", 344)]),
    mega(260, "Swampert", &[("Mega", 352)]),
    mega(302, "Sableye", &[("Mega", 396)]),
    mega(319, "Sharpedo", &[("Mega", 419)]),
    mega(323, "Camerupt", &[("Mega", 424)]),
    mega(334, "Altaria", &[("Mega", 436)]),
    mega(362, "Glalie", &[("Mega", 475)]),
    mega(373, "Salamence", &[("Mega", 487)]),
    mega(376, "Metagross", &[("Mega", 491)]),
    mega(380, "Latias", &[("Mega", 497)]),
    mega(381, "Latios", &[("Mega", 499)]),
    mega(382, "Kyogre", &[("Primal", 501)]),
    mega(383, "Groudon", &[("Primal", 504)]),
    mega(384, "Rayquaza", &[("Mega", 505)]),
    mega(428, "Lopunny", &[("Mega", 563)]),
    mega(475, "Gallade", &[("Mega", 616)]),
    mega(531, "Audino", &[("Mega", 688)]),
    mega(719, "Diancie", &[("Mega", 968)]),
    Species { number: 720, name: "Hoopa", forms: &[("Unbound", 971)], mega: false },
];

/// The item that a Pokémon of this species holds to change its form in a battle.
fn stone(species: u16) -> Result<u16, String> {
    let new = NEW_STONES.iter().position(|&(number, _)| number == species).map(|place| FIRST_PACK_ITEM + place as u16);
    new.or_else(|| GAME_ITEMS.iter().find(|(number, _)| *number == species).map(|&(_, item)| item)).ok_or_else(|| format!("The species {species} has no stone."))
}

fn file(archive: &Garc, id: usize) -> Result<Vec<u8>, String> {
    archive.first_file_decompressed(id).ok_or_else(|| format!("The file {id} is missing."))
}

/// The file of a new item as the Item page writes it (see `gen6_item::custom`): no rule and no action of the Bag.
fn item_file(id: u16, texts: &[[TextFile; 2]], game_item: usize, data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = b"SITM\x01".to_vec();
    out.extend_from_slice(&id.to_le_bytes());
    out.push(0);
    for language in texts {
        let [names, descriptions] = language;
        let name = names.text(game_item).ok_or("A name of an item is missing.")?;
        let description = descriptions.text(game_item).ok_or("A description of an item is missing.")?;
        // The message of the Bag is empty: the item is not used from the Bag.
        for line in [name.as_str(), description.as_str(), ""] {
            let units = text::text_to_chars(line)?;
            out.extend_from_slice(&(units.len() as u16).to_le_bytes());
            out.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
        }
    }
    out.extend_from_slice(data);
    // Not used from the Bag, no picture of another item, no action.
    out.extend_from_slice(&[0, 0, 0, 0]);
    Ok(out)
}

fn icon(archive: &Garc, id: u16) -> Result<Vec<u8>, String> {
    let clim = Clim::parse(&file(archive, id.into())?)?;
    let picture = image::RgbaImage::from_raw(clim.width() as u32, clim.height() as u32, clim.to_rgba()?).ok_or("An icon has a wrong size.")?;
    let picture = image::imageops::crop_imm(&picture, 0, 0, 40, 30).to_image();
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(png.into_inner())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [romfs, out] = args.as_slice() else { return Err("Usage: make_oras_forms_pack <romfs> <out>".into()) };
    let dump = Dump::open(romfs)?;
    if dump.game().is_x_y() {
        return Err("This dump is of X or Y: give the one of Omega Ruby or Alpha Sapphire.".into());
    }
    Game::set_current(dump.game());
    let open = |number| Garc::open(&dump.archive(number));
    let (data, icons, models) = (open(DATA_ARCHIVE)?, open(ICON_ARCHIVE)?, open(MODEL_ARCHIVE)?);
    let list = file(&models, 0)?;

    let mut pack = Pack {
        id: "oras-forms".into(),
        name: "Forms of Omega Ruby and Alpha Sapphire".into(),
        version: "1".into(),
        credit: "Data, icons and models of Pokémon Omega Ruby and Alpha Sapphire (Game Freak), from your own dump of the game.".into(),
        games: Some(PackGames::Xy),
        ..Pack::default()
    };
    let item_data = open(ITEM_ARCHIVE)?;
    let item_icons = open(gen6_core::item_icons::ARCHIVE)?;
    let texts = text::LANGUAGES
        .iter()
        .map(|language| {
            let garc = open(language.archive)?;
            let read = |number: usize| garc.first_file(text::native(number)).ok_or_else(|| "A file of texts is missing.".to_string()).and_then(TextFile::from_bytes);
            Ok([read(ITEM_TEXTS[0])?, read(ITEM_TEXTS[1])?])
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (place, &(_, game_item)) in NEW_STONES.iter().enumerate() {
        let id = FIRST_PACK_ITEM + place as u16;
        let game_item = usize::from(game_item);
        let picture = gen6_core::item_icons::file_of(game_item).ok_or("An item has no picture.")?;
        let rgba = gen6_core::item_icons::decode(&file(&item_icons, picture)?)?;
        let side = gen6_core::item_icons::SIZE;
        let name = texts[2][0].text(game_item).ok_or("A name of an item is missing.")?;
        for (suffix, bytes) in [("bin", item_file(id, &texts, game_item, &file(&item_data, game_item)?)?), ("bclim", Clim::from_rgba_icon(side, side, &rgba)?.to_bytes())] {
            let target = format!("{id}.{suffix}");
            pack.file_data.insert(target.clone(), bytes);
            pack.files.push(PackFile { kind: FileKind::NewItem, target: target.clone(), file: target, label: name.clone(), games: None });
        }
    }

    // The name of each model of the pack, and the number of its file in the archive of the models.
    let mut sources = std::collections::BTreeMap::new();
    for species in SPECIES {
        let entry = file(&data, species.number.into())?;
        let first_form = usize::from(u16::from_le_bytes([entry[FIRST_FORM_FILE], entry[FIRST_FORM_FILE + 1]]));
        let at = 4 * (usize::from(species.number) - 1);
        let (first_model, count) = (usize::from(u16::from_le_bytes([list[at], list[at + 1]])), usize::from(list[at + 2]));
        // The models of the new forms are the last ones of the species (the female model comes before them).
        let first_slot = count.checked_sub(species.forms.len()).ok_or_else(|| format!("{} has not enough models.", species.name))?;
        for (k, &(form_name, icon_file)) in species.forms.iter().enumerate() {
            let mut bytes = file(&data, first_form + k)?;
            if first_form == 0 || bytes.len() != gen6_pack::pack::DATA_SIZE {
                return Err(format!("{}: the data of the form is missing.", species.name));
            }
            for ability in &mut bytes[ABILITIES] {
                if let Some(&(_, other)) = OTHER_ABILITIES.iter().find(|(from, _)| from == ability) {
                    *ability = other;
                }
            }
            let form = k as u16 + 1;
            let model = format!("{}-{form}", species.number);
            sources.insert(model.clone(), first_model + first_slot + k);
            pack.forms.push(PackForm {
                species: Ref::Game(species.number),
                form,
                name: form_name.into(),
                model: Some(ModelRef::File { file: model }),
                female_model: None,
                data: gen6_pack::pack::to_hex(&bytes),
                mega: Some(if species.mega { MegaCondition::Item(stone(species.number)?) } else { MegaCondition::Never }),
                gender: None,
                moves: Vec::new(),
                games: None,
                retired: false,
            });
            let name = format!("{}-{form}", species.number);
            pack.icon_files.insert(name.clone(), icon(&icons, icon_file)?);
            pack.icons.push(PackIcon { species: Ref::Game(species.number), form, file: name, game_file: None, label: format!("{} ({form_name})", species.name) });
        }
    }
    pack.check()?;
    pack.save_with_models(std::path::Path::new(out), &mut |name| {
        let &model = sources.get(name).ok_or_else(|| format!("Unknown model {name}."))?;
        (0..MODEL_FILES).map(|k| file(&models, Game::model_file(model) + k)).collect()
    })?;
    println!("{} forms in {out}", pack.forms.len());
    Ok(())
}
