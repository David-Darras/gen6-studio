//! From the dump to the new species: reads the two models, grafts the part, makes the files of the model and the pack.

use crate::graft::{self, Branch, Settings};
use crate::site::Sheet;
use gen6_core::game::Game;
use gen6_core::model::{parse_model, parse_textures, Model, Texture};
use gen6_core::motion::MotionPack;
use gen6_core::render::{render, Camera};
use gen6_core::{Dump, Garc, SdCard};
use gen6_modelport::animate::motion_name;
use gen6_modelport::convert::{Templates, POOL};
use gen6_modelport::files::{model_files, TemplatePacks};
use gen6_modelport::gltf::{self, Source};
use gen6_modelport::pc;
use gen6_pack::library::Library;
use gen6_ui::task::Progress;
use gen6_pack::pack::{to_hex, ModelRef, Move, Pack, PackFusion, PackIcon, PackSpecies, Ref, SpeciesExtras};
use gen6_species::model_export::{glb_with_shiny, motion_frames, Clip};
use std::collections::{BTreeMap, HashMap};

/// The archive of the models, of the data of the species and of the moves that they learn.
const MODELS: usize = 8;
const SPECIES_DATA: usize = 195;
const LEARNSETS: usize = 191;
/// The places of the files of a model among its files.
const SHAPE: usize = 0;
const PICTURES: usize = 2;
const SHINY_PICTURES: usize = 3;
const BATTLE_MOTIONS: usize = 5;
const AMIE_MOTIONS: usize = 6;
/// The species that gives the materials that the converter starts from.
const TEMPLATE: u16 = 25;
/// The most moves that a species learns by level.
const MOST_MOVES: usize = 25;
/// The size of an icon of a species.
const ICON: (u32, u32) = (40, 30);

/// What the user chose: the model is made from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    /// The Pokémon that keeps its body. It gives the head on the page of the fusion.
    pub body: u16,
    /// The Pokémon that gives parts.
    pub parts: u16,
    pub settings: Settings,
}

/// The model of a fusion: the files that the game reads, and what the page needs to draw them.
pub struct Made {
    pub files: Vec<Vec<u8>>,
    model: Model,
    textures: HashMap<String, Texture>,
    shiny: HashMap<String, Texture>,
    motions: MotionPack,
}

fn first_file(list: &[u8], species: u16) -> Result<usize, String> {
    let at = (usize::from(species).max(1) - 1) * 4;
    let entry = list.get(at..at + 2).ok_or("The list of the models is cut.")?;
    Ok(Game::model_file(usize::from(u16::from_le_bytes([entry[0], entry[1]]))))
}

struct Models {
    archive: Garc,
    list: Vec<u8>,
}

impl Models {
    fn open(dump: &Dump) -> Result<Models, String> {
        let archive = Garc::open(&dump.archive(MODELS))?;
        let list = archive.first_file(0).ok_or("The list of the models is missing.")?.to_vec();
        Ok(Models { archive, list })
    }

    /// A file of the model of a species, `offset` places after its first one.
    fn file(&self, species: u16, offset: usize) -> Result<Vec<u8>, String> {
        let id = first_file(&self.list, species)? + offset;
        self.archive.first_file_decompressed(id).ok_or_else(|| format!("The file {id} of the model archive is missing."))
    }

    /// The model of a species as a glTF file with its motions and its shiny pictures, read as an import reads it.
    fn source(&self, species: u16) -> Result<Source, String> {
        let (model, textures) = gen6_species::read_game_model(&self.archive, usize::from(species), 0)?;
        let shiny = self.file(species, SHINY_PICTURES)?;
        let shiny = parse_textures(pc::entries(&shiny)?.first().ok_or("A file of pictures is empty.")?)?;
        let by_name = |list: Vec<Texture>| list.into_iter().map(|t| (t.name.clone(), t)).collect::<HashMap<_, _>>();
        let (textures, shiny) = (by_name(textures), by_name(shiny));
        let mut clips = Vec::new();
        for (battle, offset) in [(true, BATTLE_MOTIONS), (false, AMIE_MOTIONS)] {
            let data = self.file(species, offset)?;
            let Some(entry) = pc::entries(&data)?.first().copied() else { continue };
            let pack = MotionPack::parse(entry)?;
            for index in (0..pack.len()).filter(|&i| pack.has(i)) {
                let Ok(motion) = pack.motion(index) else { continue };
                clips.push(Clip { name: motion_name(battle, index), frames: motion_frames(&model, &pack, &motion) });
            }
        }
        gltf::read_bytes(&glb_with_shiny(&model, &textures, &clips, Some((&model, &shiny)))?, None)
    }

    fn templates(&self) -> Result<(Templates, TemplatePacks), String> {
        let pool: Vec<Vec<u8>> = POOL.iter().map(|&species| self.file(species as u16, 0)).collect::<Result<_, _>>()?;
        let file = |offset| self.file(TEMPLATE, offset);
        let templates = Templates::open(&file(0)?, &pool, &file(BATTLE_MOTIONS)?, &file(AMIE_MOTIONS)?)?;
        let packs = TemplatePacks { face: file(1)?, battle: file(BATTLE_MOTIONS)?, amie: file(AMIE_MOTIONS)?, setting: file(7)? };
        Ok((templates, packs))
    }
}

/// The bones of a species that can start a part.
pub fn branches(dump: &Dump, species: u16) -> Result<Vec<Branch>, String> {
    Ok(graft::branches(&Models::open(dump)?.source(species)?))
}

/// The name of the model inside its files: it differs from the names of the game.
fn model_name(recipe: &Recipe) -> String {
    format!("pm{:04}_{:02}", recipe.body, 80 + recipe.parts % 20)
}

pub fn build(dump: &Dump, recipe: &Recipe) -> Result<Made, String> {
    let models = Models::open(dump)?;
    let body = models.source(recipe.body)?;
    let donor = models.source(recipe.parts)?;
    let fused = graft::graft(body, &donor, &recipe.settings)?;
    let (templates, packs) = models.templates()?;
    let files = model_files(&fused, &templates, &packs, &model_name(recipe), 1.0)?;

    let inside = |place: usize| -> Result<Vec<u8>, String> {
        let file = files.get(place).ok_or("The model has not all its files.")?;
        Ok(pc::entries(file)?.first().ok_or("A file of the model is empty.")?.to_vec())
    };
    let textures = |place| -> Result<HashMap<String, Texture>, String> { Ok(parse_textures(&inside(place)?)?.into_iter().map(|t| (t.name.clone(), t)).collect()) };
    let model = parse_model(&inside(SHAPE)?)?;
    let (textures, shiny) = (textures(PICTURES)?, textures(SHINY_PICTURES)?);
    let motions = MotionPack::parse(&inside(BATTLE_MOTIONS)?)?;
    Ok(Made { files, model, textures, shiny, motions })
}

impl Made {
    /// A picture of the model in a battle motion, `size` pixels wide and high, with a clear background.
    pub fn picture(&self, motion: usize, shiny: bool, yaw: f32, size: usize) -> Vec<u8> {
        let camera = Camera { yaw, pitch: 0.2, zoom: 1.0, outline: true, inside: false };
        let textures = if shiny { &self.shiny } else { &self.textures };
        match self.motions.motion(motion) {
            Ok(found) => {
                let pose = found.pose(self.motions.joints.len(), (f32::from(found.frames) * 0.4).floor());
                render(&gen6_core::posing::posed(&self.model, &self.motions, &pose), textures, &camera, size, size)
            }
            Err(_) => render(&self.model, textures, &camera, size, size),
        }
    }

    /// The icon of the species: the model seen from the front, cut to its edges, as a PNG file.
    fn icon(&self) -> Result<Vec<u8>, String> {
        const SIZE: u32 = 200;
        let picture = image::RgbaImage::from_raw(SIZE, SIZE, self.picture(0, false, 2.6, SIZE as usize)).ok_or("The picture of the icon is wrong.")?;
        let drawn: Vec<(u32, u32)> = picture.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 0).map(|(x, y, _)| (x, y)).collect();
        let edge = |of: fn(&(u32, u32)) -> u32| (drawn.iter().map(of).min().unwrap_or(0), drawn.iter().map(of).max().unwrap_or(SIZE - 1));
        let ((left, right), (top, bottom)) = (edge(|p| p.0), edge(|p| p.1));
        let cut = image::imageops::crop_imm(&picture, left, top, right - left + 1, bottom - top + 1).to_image();
        let small = image::DynamicImage::ImageRgba8(cut).resize(ICON.0, ICON.1, image::imageops::FilterType::Lanczos3).to_rgba8();
        let mut icon = image::RgbaImage::new(ICON.0, ICON.1);
        image::imageops::overlay(&mut icon, &small, i64::from((ICON.0 - small.width()) / 2), i64::from(ICON.1 - small.height()));
        let mut out = std::io::Cursor::new(Vec::new());
        icon.write_to(&mut out, image::ImageFormat::Png).map_err(|e| format!("The icon: {e}"))?;
        Ok(out.into_inner())
    }
}

/// The number of an ability from its English name.
fn ability(name: &str, names: &[String]) -> Option<u8> {
    let simple = gen6_ui::picker::simple(name);
    names.iter().position(|n| gen6_ui::picker::simple(n) == simple).and_then(|place| u8::try_from(place + 1).ok())
}

/// The moves of the two Pokémon, by level, each one time.
fn moves(learnsets: &[Vec<u8>]) -> Vec<Move> {
    let mut moves: Vec<Move> = Vec::new();
    for learnset in learnsets {
        for pair in learnset.chunks_exact(4) {
            let id = u16::from_le_bytes([pair[0], pair[1]]);
            if id == 0xFFFF {
                break;
            }
            if !moves.iter().any(|m| m.id == id) {
                moves.push(Move { id, level: pair[2] });
            }
        }
    }
    moves.sort_by_key(|m| m.level);
    moves.truncate(MOST_MOVES);
    moves
}

/// The length of the data of a species in the files of X and Y. The other games have more bytes at the end (their move tutors).
const SHORT_DATA_SIZE: usize = 0x40;

/// The data of the new species: the data of the first Pokémon with what the page says. A pack has the length of Omega Ruby and Alpha
/// Sapphire in all the games: the bytes that X and Y do not have stay at 0.
fn data(first: &[u8], sheet: &Sheet, ability_names: &[String]) -> Result<Vec<u8>, String> {
    if first.len() < SHORT_DATA_SIZE {
        return Err("The data of the species is cut.".into());
    }
    let mut data = first.to_vec();
    data.resize(gen6_pack::pack::DATA_SIZE, 0);
    data[..6].copy_from_slice(&sheet.stats);
    data[6..8].copy_from_slice(&sheet.types);
    let number = |name: Option<&String>| name.and_then(|n| ability(n, ability_names));
    let main = number(sheet.abilities.first()).ok_or_else(|| format!("This game has no ability '{}'.", sheet.abilities.join(", ")))?;
    let second = number(sheet.abilities.get(1)).unwrap_or(main);
    // The game has one place for a hidden ability: the last one of the page.
    let hidden = sheet.hidden_abilities.iter().rev().find_map(|n| ability(n, ability_names)).unwrap_or(main);
    data[0x18..0x1B].copy_from_slice(&[main, second, hidden]);
    // No other form.
    data[0x1C..0x20].fill(0);
    data[0x20] = 1;
    data[0x24..0x26].copy_from_slice(&sheet.height.to_le_bytes());
    data[0x26..0x28].copy_from_slice(&sheet.weight.to_le_bytes());
    Ok(data)
}

/// Adds the fusion as a new species: a pack of its own, installed and written on the SD card. Gives the number of the species.
/// With large packs on the card, the files take some seconds: run it in a thread. A stop that comes before the files are written changes
/// nothing on the card.
pub fn add(sd: &SdCard, dump: &Dump, recipe: &Recipe, sheet: &Sheet, made: &Made, progress: &Progress) -> Result<u16, String> {
    progress.set_total(4);
    let next = || if progress.step() { Ok(()) } else { Err("Stopped: the species is not added.".to_string()) };
    let personal = Garc::open(&dump.archive(SPECIES_DATA))?;
    let first = personal.first_file(usize::from(recipe.body)).ok_or("The data of the species is missing.")?.to_vec();
    let learnsets = Garc::open(&dump.archive(LEARNSETS))?;
    let learnsets: Vec<Vec<u8>> = [recipe.body, recipe.parts].iter().filter_map(|&s| learnsets.first_file_decompressed(usize::from(s))).collect();
    let data = data(&first, sheet, &gen6_species_base::live::abilities())?;

    let name = sheet.name.clone();
    let mut pack = Pack { id: format!("fusion-{}-{}", recipe.body, recipe.parts), name: format!("Fusion {name}"), version: "1".into(), ..Pack::default() };
    pack.credit = format!("Name and data: Pokémon Infinite Fusion ({}).", crate::site::address(recipe.body, recipe.parts));
    pack.species.push(PackSpecies { name: name.clone(), model: ModelRef::File { file: name.clone() }, data: to_hex(&data), moves: moves(&learnsets), evolutions: Vec::new() });
    pack.fusions.push(PackFusion { body: Ref::Game(recipe.body), parts: Ref::Game(recipe.parts), fusion: Ref::key(&name) });
    let mut extras = SpeciesExtras::default();
    for language in ["en", "fr", "it", "de", "es"] {
        for (field, text) in [("name", &name), ("category", &sheet.category), ("entry", &sheet.entry)] {
            extras.texts.entry(field.into()).or_insert_with(BTreeMap::new).insert(language.into(), text.clone());
        }
    }
    pack.extras.insert(name.clone(), extras);
    pack.icons.push(PackIcon { species: Ref::key(&name), form: 0, file: name.clone(), game_file: None, label: name.clone() });
    pack.icon_files.insert(name.clone(), made.icon()?);
    pack.check()?;

    let file = std::env::temp_dir().join(format!("gen6-{}.gen6pack", pack.id));
    pack.save_with_models(&file, &mut |_| Ok(made.files.clone()))?;
    let installed = (|| {
        next()?;
        let mut library = Library::open(sd)?;
        next()?;
        library.install(Pack::open(&file)?)?;
        next()?;
        library.apply(sd, dump)?;
        library.number_of(&name).ok_or_else(|| format!("The species '{name}' has no number."))
    })();
    // The library copied the pack on the SD card.
    let _ = std::fs::remove_file(&file);
    installed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_takes_what_the_page_says() {
        let names: Vec<String> = ["Stench", "Flash Fire", "Drought"].iter().map(|s| s.to_string()).collect();
        let sheet = Sheet { stats: [1, 2, 3, 4, 5, 6], types: [16, 9], abilities: vec!["Flash Fire".into()], hidden_abilities: vec!["Drought".into(), "Unknown".into()], height: 100, weight: 234, ..Sheet::default() };
        let made = data(&[0xAA; 80], &sheet, &names).unwrap();
        assert_eq!(&made[..8], &[1, 2, 3, 4, 5, 6, 16, 9]);
        assert_eq!(&made[0x18..0x1B], &[2, 2, 3]);
        assert_eq!((made[0x20], made[0x24], made[0x26]), (1, 100, 234));
        // The data of X and Y is shorter: the end is empty.
        let short = data(&[0xAA; SHORT_DATA_SIZE], &sheet, &names).unwrap();
        assert_eq!((short.len(), &short[..SHORT_DATA_SIZE]), (gen6_pack::pack::DATA_SIZE, &made[..SHORT_DATA_SIZE]));
        assert!(short[SHORT_DATA_SIZE..].iter().all(|&byte| byte == 0));
        assert!(data(&[0xAA; 10], &sheet, &names).is_err());
    }

    #[test]
    fn a_move_of_the_two_is_learned_one_time() {
        let learnsets = [vec![1, 0, 5, 0, 0xFF, 0xFF, 0xFF, 0xFF], vec![1, 0, 1, 0, 2, 0, 1, 0]];
        assert_eq!(moves(&learnsets), vec![Move { id: 2, level: 1 }, Move { id: 1, level: 5 }]);
    }
}
