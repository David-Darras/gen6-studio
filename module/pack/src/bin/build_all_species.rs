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

//! Makes one pack with every species of the generations VII to IX: the data, the texts, the icons, the cries and the pictures come
//! from the packs given, and the models are converted again from the romfs of a modified Ultra Moon. The species that no pack has
//! (Legends: Arceus) are read from that romfs.
//!
//! `build_all_species <dump of Alpha Sapphire> <romfs "a" folder of Ultra Moon> <out pack> <pack>...`
//!
//! The pictures of the Pokédex of the new models are made after, with `make_pictures`.

use gen6_core::{game::Game, Dump, Garc};
use gen6_modelport::{convert, gen7, gen7_model};
use gen6_pack::pack::{cry_key, from_hex, to_hex, Gender, Move, PackForm, PackIcon, PackSpecies, SpeciesExtras, DATA_SIZE, MAX_MOVES};
use gen6_pack::{ModelRef, Pack, Ref};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The archives of Ultra Moon, under its folder `a`.
const PERSONAL: &str = "0/1/7";
const LEARNSETS: &str = "0/1/3";
const ICONS: &str = "0/6/2";
const CRIES: &str = "0/7/3";
const MODELS: &str = "0/9/4";
/// The texts of each language, and the file of the names of the species in them.
const LANGUAGES: [&str; 8] = ["ja", "ja_kanji", "en", "fr", "it", "de", "es", "ko"];
const NAME_FILE: usize = 60;
/// Where the added species are in the icons and in the cries, as a distance to their national number.
const ICON_SHIFT: usize = 346;
const FIRST_CRY: (usize, usize) = (5334, 808);
/// What this game has: the abilities, the moves and the items after these numbers are not in it.
const LAST_ABILITY: u8 = 191;
const LAST_MOVE: u16 = 621;
const LAST_ITEM: u16 = 775;
/// The first and the last species that no pack has.
const MISSING: std::ops::RangeInclusive<usize> = 899..=905;

/// The category and the description of the species that no pack has, in English and in French. The game has no official text for
/// them: the descriptions are written for this pack.
const NEW_TEXTS: &[(&str, &str, &str, &str)] = &[
    ("Big Horn Pokémon", "Pokémon Grande Corne", "The orbs on its horns glow when it uses\nits strange powers to shape the air\naround them.", "Les orbes de ses bois brillent quand il\nuse de ses étranges pouvoirs pour\nplier l'air autour d'eux."),
    ("Axe Pokémon", "Pokémon Hache", "The stone crust of its arms works as two\nheavy axes. It cuts down thick trees\nwith one swing.", "La croûte de pierre de ses bras forme\ndeux lourdes haches. Il abat un gros\narbre d'un seul coup."),
    ("Peat Pokémon", "Pokémon Tourbe", "It wears a coat of hardened peat. Its\nnose finds what lies buried deep in\nthe ground.", "Il porte une armure de tourbe durcie.\nSon flair trouve ce qui est enfoui très\nprofond dans le sol."),
    ("Big Fish Pokémon", "Pokémon Gros Poisson", "The souls of fish that did not finish\ntheir journey give it the strength to\nswim up any river.", "Les âmes de poissons qui n'ont pas fini\nleur voyage lui donnent la force de\nremonter toutes les rivières."),
    ("Free Climb Pokémon", "Pokémon Grimpeur", "It climbs bare cliffs with its long claws.\nIts venom stops the prey that tries to\nrun away.", "Il escalade les falaises avec ses longues\ngriffes. Son venin arrête la proie qui\ntente de fuir."),
    ("Pin Cluster Pokémon", "Pokémon Amas d'Épines", "Its spines carry a strong venom. It\nrolls into its foes and leaves them\nfull of poisoned needles.", "Ses piques portent un puissant venin. Il\nroule sur ses ennemis et les laisse\ncriblés d'aiguilles empoisonnées."),
    ("Love-Hate Pokémon", "Pokémon Amour-Haine", "It flies over the sea at the end of\nwinter. Its arrival tells people that\nspring is near.", "Il survole la mer à la fin de l'hiver.\nSa venue annonce aux gens que le\nprintemps est proche."),
];

const SILVALLY: usize = 773;

/// The number, the category and the description of species that a pack holds without texts, in English and in French. The
/// descriptions are written for this pack.
const PLAIN_TEXTS: &[(usize, &str, &str, &str, &str)] = &[
    (808, "Hex Nut Pokémon", "Pokémon Écrou", "Its body is liquid steel. It eats metal\nto grow and makes electricity with the\nnut on its head.", "Son corps est fait d'acier liquide. Il\nmange du métal pour grandir et produit\ndu courant avec son écrou."),
    (809, "Hex Nut Pokémon", "Pokémon Écrou", "Many small bodies of metal joined into\none giant. The strength of its arms can\nbreak a wall of iron.", "De nombreux petits corps de métal unis\nen un géant. La force de ses bras peut\nbriser un mur de fer."),
];

struct Source {
    root: std::path::PathBuf,
    personal: Garc,
    table: gen7::Table,
    models: Garc,
}

fn open(root: &Path, name: &str) -> Result<Garc, String> {
    Garc::open(&root.join(name))
}

fn read(archive: &Garc, file: usize) -> Result<Vec<u8>, String> {
    archive.first_file_decompressed(file).ok_or_else(|| format!("The file {file} is not in an archive of Ultra Moon."))
}

/// The lines of a file of texts, read without the checks that a file that the studio writes back needs.
fn lines(data: &[u8]) -> Vec<String> {
    let half = |at: usize| data.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    let word = |at: usize| u32::from(half(at)) | u32::from(half(at + 2)) << 16;
    (0..usize::from(half(2)))
        .map(|line| {
            let (start, length) = (word(20 + 8 * line) as usize, usize::from(half(24 + 8 * line)));
            let mut key = 0x7C89u16.wrapping_add(0x2983u16.wrapping_mul(line as u16));
            let chars: Vec<u16> = (0..length)
                .map(|i| {
                    let c = half(16 + start + 2 * i) ^ key;
                    key = key.rotate_left(3);
                    c
                })
                .take_while(|&c| c != 0)
                .collect();
            String::from_utf16_lossy(&chars)
        })
        .collect()
}

impl Source {
    fn personal_of(&self, species: usize, form: usize) -> Result<Vec<u8>, String> {
        let base = read(&self.personal, species)?;
        // A species whose forms have no data of their own gives no place for them.
        let at = usize::from(u16::from_le_bytes([base[0x1C], base[0x1D]]));
        if form == 0 || at == 0 {
            return Ok(base);
        }
        read(&self.personal, at + form - 1)
    }

    fn form_count(&self, species: usize) -> Result<usize, String> {
        Ok(usize::from(read(&self.personal, species)?[0x20]).max(1))
    }

    /// The 8 files of the model of a form, converted.
    fn convert(&self, species: usize, form: usize, templates: &convert::Templates, borrowed: &gen7_model::Borrowed) -> Result<Vec<Vec<u8>>, String> {
        let model = self.table.model(species, form).ok_or("Ultra Moon has no model for this species.")?;
        let motions = self.table.motion_model(species, model);
        // A form that looks like another one (a Totem, for example) has no pictures: only its settings are its own.
        let empty = gen6_modelport::pc::entries(&read(&self.models, 2 + gen7::FILES_PER_MODEL * model)?)?.iter().all(|e| e.is_empty());
        let files = (0..gen7::FILES_PER_MODEL)
            .map(|k| {
                let owner = if (empty && k < 8) || (gen7::BATTLE_FILE..8).contains(&k) { motions } else { model };
                read(&self.models, 1 + gen7::FILES_PER_MODEL * owner + k)
            })
            .collect::<Result<Vec<_>, _>>()?;
        gen7_model::model_files(&files, templates, borrowed, &format!("pm{species:04}_{form:02}"))
    }
}

/// The 80 bytes of a pack from the data of Ultra Moon: what this game does not have is left out.
fn species_data(entry: &[u8]) -> Vec<u8> {
    let mut data = entry[..0x3C].to_vec();
    data.resize(DATA_SIZE, 0);
    for at in [0x0C, 0x0E, 0x10] {
        if u16::from_le_bytes([data[at], data[at + 1]]) > LAST_ITEM {
            data[at] = 0;
            data[at + 1] = 0;
        }
    }
    let usable = data[0x18..0x1B].iter().copied().find(|&a| a != 0 && a <= LAST_ABILITY).unwrap_or(1);
    for ability in &mut data[0x18..0x1B] {
        if *ability > LAST_ABILITY {
            *ability = usable;
        }
    }
    data[0x1C..0x20].fill(0);
    data[0x20] = 1;
    data
}

/// The picture of an icon of Ultra Moon: 40 × 30 pixels, stored turned a quarter in a texture of 32 × 64 places of RGBA5551.
fn icon_png(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 4096 {
        return Err("An icon of Ultra Moon is cut.".into());
    }
    let mut picture = image::RgbaImage::new(40, 30);
    for y in 0..30usize {
        for x in 0..40usize {
            let (u, v) = (30 - y, x + 12);
            let inside = (0..3).fold(0, |m, k| m | (u >> k & 1) << (2 * k) | (v >> k & 1) << (2 * k + 1));
            let at = 2 * (((v / 8) * 4 + u / 8) * 64 + inside);
            let color = u16::from_le_bytes([data[at], data[at + 1]]);
            let channel = |shift: u16| ((color >> shift & 31) * 255 / 31) as u8;
            picture.put_pixel(x as u32, y as u32, image::Rgba([channel(11), channel(6), channel(1), if color & 1 == 1 { 255 } else { 0 }]));
        }
    }
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(png)
}

/// The number in Ultra Moon of a form that its name tells, when its data in the pack is not reliable or its stats changed.
fn named_form(species: usize, name: &str) -> Option<usize> {
    match name {
        "Galarian" if species == 52 || species == 555 => Some(2),
        "Galarian Zen" => Some(3),
        "Galarian" | "Crowned" => Some(1),
        _ => None,
    }
}

/// Some forms of the old packs have no stats, or the stats of another form: they take the data of Ultra Moon.
fn repair_forms(pack: &mut Pack, source: &Source, number_of: &dyn Fn(&Ref) -> Option<usize>) -> Result<Vec<String>, String> {
    let mut repaired = Vec::new();
    for form in &mut pack.forms {
        let Some(number) = number_of(&form.species) else { continue };
        let data = from_hex(&form.data)?;
        let empty = data[..6].contains(&0);
        let own = if form.name.starts_with("Galarian") { named_form(number, &form.name) } else { empty.then_some(usize::from(form.form)) };
        let Some(own) = own.filter(|&k| k < source.form_count(number).unwrap_or(0)) else { continue };
        let theirs = source.personal_of(number, own)?;
        if empty || theirs[..8] != data[..8] {
            form.data = to_hex(&species_data(&theirs));
            repaired.push(format!("{number} {}", form.name));
        }
    }
    Ok(repaired)
}

/// The forms of Silvally have no data of their own: each has the data of the species, and the type that its number names.
fn repair_silvally(pack: &mut Pack, source: &Source, number_of: &dyn Fn(&Ref) -> Option<usize>) -> Result<usize, String> {
    let base = species_data(&source.personal_of(SILVALLY, 0)?);
    let mut repaired = 0;
    for form in pack.forms.iter_mut().filter(|f| number_of(&f.species) == Some(SILVALLY)) {
        let mut data = base.clone();
        let kind = u8::try_from(form.form).map_err(|_| "A form of Silvally with a number that is no type.".to_string())?;
        data[6..8].copy_from_slice(&[kind, kind]);
        form.data = to_hex(&data);
        repaired += 1;
    }
    Ok(repaired)
}

/// Gives their names, texts and cry to the species of the packs that came without them.
fn complete_species(pack: &mut Pack, source: &Source, names: &[Vec<String>], numbers: &HashMap<String, usize>) -> Result<Vec<String>, String> {
    let cries = open(&source.root, CRIES)?;
    let mut completed = Vec::new();
    for species in &pack.species {
        let Some(&number) = numbers.get(&plain(&species.name)) else { continue };
        let key = cry_key(&species.name);
        if number >= FIRST_CRY.1 && !pack.cry_files.contains_key(&key) {
            let cry = read(&cries, FIRST_CRY.0 + number - FIRST_CRY.1)?;
            if !cry.starts_with(b"CWAR") || cry.len() >= 40000 {
                return Err(format!("The cry of {} is not a wave archive that the game can hold.", species.name));
            }
            pack.cry_files.insert(key, cry);
            completed.push(format!("cry of {}", species.name));
        }
        if pack.extras.contains_key(&species.name) {
            continue;
        }
        let Some((_, category, category_fr, entry, entry_fr)) = PLAIN_TEXTS.iter().find(|t| t.0 == number) else { continue };
        let mut texts: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for (k, language) in LANGUAGES.iter().enumerate() {
            let own = names[k].get(number).filter(|n| !n.is_empty() && !n.starts_with('？')).unwrap_or(&species.name);
            let french = *language == "fr";
            texts.entry("name".into()).or_default().insert(language.to_string(), if french { species.name.clone() } else { own.clone() });
            texts.entry("category".into()).or_default().insert(language.to_string(), if french { category_fr } else { category }.to_string());
            texts.entry("entry".into()).or_default().insert(language.to_string(), if french { entry_fr } else { entry }.to_string());
        }
        pack.extras.insert(species.name.clone(), SpeciesExtras { texts, egg_moves: Vec::new(), notes: Vec::new() });
        completed.push(format!("texts of {}", species.name));
    }
    Ok(completed)
}

/// The species of the source that the packs do not have, with their forms, texts, icons and cries.
fn add_missing(pack: &mut Pack, source: &Source, names: &[Vec<String>]) -> Result<(), String> {
    let learnsets = open(&source.root, LEARNSETS)?;
    let icons = open(&source.root, ICONS)?;
    let cries = open(&source.root, CRIES)?;
    let mut added = Vec::new();
    for (place, number) in MISSING.enumerate() {
        let name = names[2][number].clone();
        let learnset = read(&learnsets, number)?;
        let mut moves = Vec::new();
        let mut left_out = 0;
        for pair in learnset.chunks_exact(4) {
            let (id, level) = (u16::from_le_bytes([pair[0], pair[1]]), u16::from_le_bytes([pair[2], pair[3]]));
            if id == u16::MAX {
                break;
            }
            if id <= LAST_MOVE && moves.len() < MAX_MOVES {
                moves.push(Move { id, level: level.clamp(1, 100) as u8 });
            } else {
                left_out += 1;
            }
        }
        added.push(PackSpecies { name: name.clone(), model: ModelRef::File { file: name.clone() }, data: to_hex(&species_data(&source.personal_of(number, 0)?)), moves, evolutions: Vec::new() });
        let (category, category_fr, entry, entry_fr) = NEW_TEXTS[place];
        let mut texts: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for (k, language) in LANGUAGES.iter().enumerate() {
            let own = names[k].get(number).filter(|n| !n.is_empty() && !n.starts_with('？')).unwrap_or(&name);
            let french = *language == "fr";
            texts.entry("name".into()).or_default().insert(language.to_string(), if french { french_name(number).to_string() } else { own.clone() });
            texts.entry("category".into()).or_default().insert(language.to_string(), if french { category_fr } else { category }.to_string());
            texts.entry("entry".into()).or_default().insert(language.to_string(), if french { entry_fr } else { entry }.to_string());
        }
        let notes = if left_out > 0 { vec![format!("{left_out} moves by level are not in this game yet.")] } else { Vec::new() };
        pack.extras.insert(name.clone(), SpeciesExtras { texts, egg_moves: Vec::new(), notes });
        let file = format!("{number:04}");
        pack.icon_files.insert(file.clone(), icon_png(&read(&icons, number + ICON_SHIFT)?)?);
        pack.icons.push(PackIcon { species: Ref::Key(name.clone()), form: 0, file, game_file: None, label: name.clone() });
        let cry = read(&cries, FIRST_CRY.0 + number - FIRST_CRY.1)?;
        if !cry.starts_with(b"CWAR") || cry.len() >= 40000 {
            return Err(format!("The cry of {name} is not a wave archive that the game can hold."));
        }
        pack.cry_files.insert(cry_key(&name), cry);
        for form in 1..source.form_count(number)? {
            // The second form of Basculegion is the female one; the one of Enamorus is its Therian form.
            let female = number == 902;
            let label = if female { "Female" } else if number == 905 { "Therian" } else { "Form" };
            pack.forms.push(PackForm {
                species: Ref::Key(name.clone()),
                form: form as u16,
                name: label.to_string(),
                model: Some(ModelRef::File { file: format!("{name}#{form}") }),
                female_model: None,
                data: to_hex(&species_data(&source.personal_of(number, form)?)),
                mega: None,
                gender: female.then_some(Gender::Female),
            });
        }
    }
    // They go before the first species of the generation IX, in the order of the national numbers.
    let at = pack.species.iter().position(|s| s.name == names[2][*MISSING.end() + 1]).unwrap_or(pack.species.len());
    pack.species.splice(at..at, added);
    Ok(())
}

/// Gives the named points and the box of its settings to the motion files (5 and 6) of a model that has no point. A model
/// that has points stays as it is.
fn add_points(files: &mut [Vec<u8>]) -> Result<(), String> {
    let entries = |file: &[u8]| gen6_modelport::pc::entries(file).map(|e| e.into_iter().map(<[u8]>::to_vec).collect::<Vec<_>>());
    let settings = entries(&files[7])?;
    let box_bytes = settings.first().and_then(|s| s.get(12..36)).ok_or("The settings of the model are cut.")?;
    for file in &mut files[5..=6] {
        let mut motions = entries(file)?;
        let first = motions.first().ok_or("A motion pack is empty.")?;
        if gen6_core::motion::MotionPack::parse(first)?.nodes.is_empty() {
            gen6_modelport::points::fit(&mut motions, box_bytes)?;
            *file = gen6_modelport::pc::pack(&motions);
        }
    }
    Ok(())
}

fn french_name(number: usize) -> &'static str {
    ["Cerbyllin", "Hachécateur", "Ursaking", "Paragruel", "Farfurex", "Qwilpik", "Amovénus"][number - *MISSING.start()]
}

fn plain(name: &str) -> String {
    cry_key(name)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dump, romfs, out, packs @ ..] = args.as_slice() else { return Err("Give the dump, the folder of Ultra Moon, the out pack and the packs.".into()) };
    let dump = Dump::open(dump)?;
    Game::set_current(dump.game());
    let root = std::path::PathBuf::from(romfs);
    let models = open(&root, MODELS)?;
    let table = gen7::Table::parse(&read(&models, 0)?, models.file_count())?;
    let source = Source { personal: open(&root, PERSONAL)?, table, models, root: root.clone() };
    let names = (0..LANGUAGES.len()).map(|k| Ok(lines(&read(&open(&root, &format!("0/3/{k}"))?, NAME_FILE)?))).collect::<Result<Vec<_>, String>>()?;
    let numbers: HashMap<String, usize> = names[2].iter().enumerate().map(|(i, n)| (plain(n), i)).collect();

    // The packs together.
    let opened = packs.iter().map(|p| Pack::open(Path::new(p))).collect::<Result<Vec<_>, _>>()?;
    let mut pack = opened.first().ok_or("Give at least one pack.")?.clone();
    pack.id = "gen7-9".into();
    pack.name = "Generations VII to IX species".into();
    pack.version = "2.0".into();
    pack.credit = "Data of the species: ZettaD. 3D models: converted from the Ultra Moon expansion of Aqua.".into();
    pack.file = None;
    for other in &opened[1..] {
        pack.species.extend(other.species.clone());
        pack.forms.extend(other.forms.clone());
        pack.extras.extend(other.extras.clone());
        pack.icons.extend(other.icons.clone());
        pack.icon_files.extend(other.icon_files.clone());
        pack.cry_files.extend(other.cry_files.clone());
        pack.picture_files.extend(other.picture_files.clone());
    }
    // A category that kept the marks of the wiki it comes from.
    for extras in pack.extras.values_mut() {
        if let Some(category) = extras.texts.get_mut("category") {
            for text in category.values_mut().filter(|t| t.starts_with("{{")) {
                *text = "King Pokémon".into();
            }
        }
    }
    // The icons that an earlier run of `make_pictures` drew from the old models go: it draws them again. Their names have the number
    // or the name of the species as it is, while the icons that were given have 4 digits.
    let drawn: Vec<String> = pack
        .icons
        .iter()
        .filter(|i| i.file.strip_prefix("form-").and_then(|rest| rest.split('-').next()).is_some_and(|n| n.len() != 4 || !n.bytes().all(|b| b.is_ascii_digit())))
        .map(|i| i.file.clone())
        .collect();
    pack.icons.retain(|i| !drawn.contains(&i.file));
    for name in &drawn {
        pack.icon_files.remove(name);
    }
    println!("{} icons will be drawn again from the new models", drawn.len());
    add_missing(&mut pack, &source, &names)?;

    // Which species and form each model of the pack is for, and which of them Ultra Moon has.
    let number_of = |species: &Ref| match species {
        Ref::Game(number) => Some(usize::from(*number)),
        Ref::Key(name) => numbers.get(&plain(name)).copied(),
    };
    let repaired = repair_forms(&mut pack, &source, &number_of)?;
    println!("repaired the data of {} forms: {}", repaired.len(), repaired.join(", "));
    println!("gave their type to {} forms of Silvally", repair_silvally(&mut pack, &source, &number_of)?);
    println!("completed: {}", complete_species(&mut pack, &source, &names, &numbers)?.join(", "));
    let mut jobs: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut old = Vec::new();
    for species in &pack.species {
        let ModelRef::File { file } = &species.model else { continue };
        match numbers.get(&plain(&species.name)) {
            Some(&number) => {
                jobs.insert(file.clone(), (number, 0));
            }
            None => old.push(species.name.clone()),
        }
    }
    for form in &pack.forms {
        let Some(ModelRef::File { file }) = &form.model else { continue };
        let found = number_of(&form.species).and_then(|number| {
            let count = source.form_count(number).ok()?;
            let data = from_hex(&form.data).ok()?;
            // The forms of Ultra Moon with the same stats and types as the form of the pack.
            let same: Vec<usize> = (1..count).filter(|&k| source.personal_of(number, k).is_ok_and(|p| p[..8] == data[..8])).collect();
            let own = usize::from(form.form);
            // The forms of Silvally differ by their type only, so their number tells which is which.
            let named = if number == SILVALLY { Some(own) } else { named_form(number, &form.name) }.filter(|&k| k < count);
            let chosen = named.or(if same.contains(&own) { Some(own) } else if same.len() == 1 { Some(same[0]) } else { None })?;
            // A form that Ultra Moon shows with the model of the species is not converted.
            (source.table.model(number, chosen) != source.table.model(number, 0)).then_some((number, chosen))
        });
        match found {
            Some(job) => {
                jobs.insert(file.clone(), job);
            }
            None => old.push(file.clone()),
        }
    }

    // The templates of Alpha Sapphire.
    let archive = Garc::open(&dump.archive(8))?;
    let list = read(&archive, 0)?;
    let of = |species: usize| -> Result<Vec<Vec<u8>>, String> {
        let model = usize::from(u16::from_le_bytes([list[4 * species - 4], list[4 * species - 3]]));
        (0..8).map(|k| read(&archive, Game::model_file(model) + k)).collect()
    };
    let pool = convert::POOL.iter().map(|&s| Ok(of(s as usize)?.remove(0))).collect::<Result<Vec<Vec<u8>>, String>>()?;
    let pikachu = of(25)?;
    let templates = convert::Templates::open(&pikachu[0], &pool, &pikachu[5], &pikachu[6])?;
    let borrowed = gen7_model::Borrowed { battle: &pikachu[5], amie: &pikachu[6] };

    let count = pack.model_names().len();
    let mut done = 0;
    let mut failed = Vec::new();
    let previous = |name: &str| opened.iter().find_map(|p| p.read_model(name).ok()).ok_or_else(|| format!("No pack has the model {name}."));
    pack.save_with_models(Path::new(out), &mut |name| {
        done += 1;
        if done % 50 == 0 {
            println!("{done}/{count} models");
        }
        // The added species are not in the job list of the packs: their names give them.
        let job = jobs.get(name).copied();
        let mut files = match job {
            Some((species, form)) => source.convert(species, form, &templates, &borrowed).or_else(|e| {
                failed.push(format!("{name}: {e}"));
                previous(name)
            }),
            None => previous(name),
        }?;
        // The file 5 holds the battle motions. A model with no first entrance stays in its idle motion in the air.
        files[5] = gen6_modelport::motion::short_entrance(&files[5]).map_err(|e| format!("{name}: {e}"))?;
        // The files 2 to 4 hold textures. A model that is kept from a pack can have compressed ones.
        for file in &mut files[2..=4] {
            if let Some(made) = gen6_modelport::texture::without_compressed(file).map_err(|e| format!("{name}: {e}"))? {
                *file = made;
            }
        }
        // A model that is kept from a pack can have no point for the camera, which then looks into the ground.
        add_points(&mut files).map_err(|e| format!("{name}: {e}"))?;
        Ok(files)
    })?;
    println!("species {} forms {} models {count} converted {}", pack.species.len(), pack.forms.len(), jobs.len() - failed.len());
    println!("kept the old model ({}): {}", old.len(), old.join(", "));
    println!("failed ({}): {}", failed.len(), failed.join(" | "));
    Ok(())
}
