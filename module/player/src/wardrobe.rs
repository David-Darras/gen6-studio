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

//! The character of X and Y dressed with an outfit: the pieces of the clothes put on one skeleton.
//!
//! An archive for the maps and one for the battles hold, for each character, seven tables, the models and the
//! textures. The first table gives the part and the design of each piece; the part gives its models; the design
//! gives its textures.

use gen6_core::fashion::{self, Values};
use gen6_core::model::{parse_model, parse_textures, replace_texture, Bone, Model, Texture};
use gen6_core::{archive_path, lz, Dump, Garc, SdCard};
use gen6_modelport::skeleton::Joint;
use std::collections::HashMap;
use std::path::Path;

/// Where the files of one character start in one of the two archives: the tables, the models and the textures.
struct Places {
    tables: usize,
    models: usize,
    textures: usize,
}

/// The archives of the maps and of the battles, then the places of the girl and of the boy.
const ARCHIVES: [(usize, [Places; 2]); 2] = [
    (88, [Places { tables: 0, models: 7, textures: 65 }, Places { tables: 390, models: 397, textures: 434 }]),
    (89, [Places { tables: 0, models: 7, textures: 71 }, Places { tables: 449, models: 456, textures: 495 }]),
];

/// The folders of the SD card for the files of the two archives that are replaced.
const FOLDERS: [&str; 2] = ["player/clothes", "player/battle_clothes"];

/// The model of a part that stands for no model: the skeleton of the character.
const NO_MODEL: i16 = 1;

/// The table that says which parts each model is made of.
const MODEL_PARTS_TABLE: usize = 5;
/// The table that says which textures go on which models, and after it the make-up.
const MODEL_TEXTURE_TABLE: usize = 6;
/// The size of one record of the make-up.
const MAKE_RECORD: usize = 28;
/// How a picture of make-up goes on the face: its color times the face, the picture itself over the face, or (the
/// other values) its color over the face.
const BLEND_COLOR_MULTIPLY: u8 = 0;
const BLEND_PICTURE: u8 = 1;

struct MakeRecord {
    part: i16,
    kind: i16,
    blend: u8,
    textures: [i16; 2],
}

struct MakeUp {
    blend: u8,
    color: [u8; 3],
    eyes: Option<String>,
    skin: Option<String>,
}

/// The records of the textures of the make-up. The table of the models starts with the offsets of its parts, the
/// last one being its end; then come two blocks that start with their size.
fn make_records(table: &[u8]) -> Option<Vec<MakeRecord>> {
    let at = |at: usize| number(table, at).and_then(|value| usize::try_from(value).ok());
    let count = at(0)? / 2;
    let mut end = at((count.checked_sub(1)?) * 2)?;
    end += end % 4;
    let start = end + at(end)?;
    let size = at(start)?;
    let records = table.get(start + 4..start + size)?;
    Some(
        records
            .chunks_exact(MAKE_RECORD)
            .filter_map(|record| Some(MakeRecord { part: number(record, 0)?, kind: number(record, 2)?, blend: record[4], textures: [number(record, 5)?, number(record, 7)?] }))
            .collect(),
    )
}

/// The clothes of one character, for the maps or for the battles.
pub struct Wardrobe {
    archive: Garc,
    sd: Option<SdCard>,
    /// The colors that the outfits choose from (see `fashion::game_colors`).
    pub palette: Vec<u8>,
    boy: bool,
    battle: bool,
    /// The textures of the character, by name, and the name of the texture of each file.
    textures: HashMap<String, Texture>,
    names: HashMap<usize, String>,
}

fn number(bytes: &[u8], at: usize) -> Option<i16> {
    Some(i16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

/// A part of a table that starts with the offsets of its parts.
fn part_of(table: &[u8], index: i16) -> Option<&[u8]> {
    let index = usize::try_from(index).ok()?;
    let (start, end) = (number(table, index * 2)?, number(table, index * 2 + 2)?);
    table.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
}

impl Wardrobe {
    pub fn open(dump: &Dump, sd: Option<&SdCard>, boy: bool, battle: bool) -> Result<Wardrobe, String> {
        if !dump.game().is_x_y() {
            return Err("The clothes are the ones of X and Y.".to_string());
        }
        let number = ARCHIVES[usize::from(battle)].0;
        let archive = Garc::open(&archive_path(dump.root(), number)).map_err(|error| format!("The archive of the clothes: {error}"))?;
        let mut wardrobe = Wardrobe { archive, sd: sd.cloned(), palette: fashion::game_colors(), boy, battle, textures: HashMap::new(), names: HashMap::new() };
        // The textures end where the tables of the next character start.
        let start = wardrobe.places().textures;
        let end = if boy { usize::MAX } else { ARCHIVES[usize::from(battle)].1[1].tables };
        for file in start..end {
            let Ok(bytes) = wardrobe.file(file) else { break };
            for (at, texture) in parse_textures(&bytes).unwrap_or_default().into_iter().enumerate() {
                if at == 0 {
                    wardrobe.names.insert(file, texture.name.clone());
                }
                wardrobe.textures.insert(texture.name.clone(), texture);
            }
        }
        Ok(wardrobe)
    }

    fn places(&self) -> &'static Places {
        &ARCHIVES[usize::from(self.battle)].1[usize::from(self.boy)]
    }

    /// A file of the archive as the game gets it: the one of the SD card when there is one.
    fn file(&self, file: usize) -> Result<Vec<u8>, String> {
        let changed = self.sd.as_ref().and_then(|sd| sd.read(&self.path(file)));
        let bytes = match &changed {
            Some(bytes) => bytes.as_slice(),
            None => self.original(file)?,
        };
        if lz::is_compressed(bytes) {
            lz::decompress(bytes)
        } else {
            Ok(bytes.to_vec())
        }
    }

    fn original(&self, file: usize) -> Result<&[u8], String> {
        self.archive.first_file(file).ok_or_else(|| format!("The archive has no file {file}."))
    }

    fn path(&self, file: usize) -> String {
        format!("{}/{file}.bin", FOLDERS[usize::from(self.battle)])
    }

    /// The files of one piece of an outfit: its model, the texture of its design and, for the face, the pictures of
    /// its make-up. The model is the first one.
    pub fn files(&self, outfit: &[u8], field: &fashion::Field) -> Vec<usize> {
        let Values::Piece(first, _) = field.values else { return Vec::new() };
        let at = fashion::get(outfit, field.bit, field.width);
        let Some((part, models, texture)) = at.checked_sub(1).and_then(|at| self.piece(usize::from(first) + at)) else { return Vec::new() };
        let mut names: Vec<String> = texture.into_iter().collect();
        if field.name == "Face" {
            names.extend(self.make_up(outfit, part).into_iter().flat_map(|layer| [layer.eyes, layer.skin]).flatten());
        }
        let model = match field.name {
            "Hairstyle" | "Fringe" => self.hair(outfit).map(|(file, _)| file),
            _ => models.first().copied(),
        };
        let mut files: Vec<usize> = model.into_iter().collect();
        files.extend(self.names.iter().filter(|(_, name)| names.contains(name)).map(|(&file, _)| file));
        files
    }

    /// True when the piece has a model of its own: the game paints some pieces on another one.
    pub fn has_model(&self, files: &[usize]) -> bool {
        files.first().and_then(|&file| self.file(file).ok()).is_some_and(|bytes| parse_model(&bytes).is_ok())
    }

    /// Writes a piece in one file: a GLB with the model and its pictures, or, for a piece without a model, its picture
    /// (PNG).
    pub fn export(&self, files: &[usize], path: &Path) -> Result<(), String> {
        let mut model = None;
        // The textures that the pieces share are in other files: the model needs them to be seen whole.
        let mut textures = self.textures.clone();
        let mut names = Vec::new();
        let mut design = None;
        for (at, &file) in files.iter().enumerate() {
            let bytes = self.file(file)?;
            if at == 0 {
                model = parse_model(&bytes).ok();
            }
            for texture in parse_textures(&bytes).unwrap_or_default() {
                // The file after the model is the one of the design: the game puts its picture on the model.
                if at == 1 && design.is_none() && !texture.name.contains("_make_") {
                    design = Some(texture.name.clone());
                }
                names.push(texture.name.clone());
                textures.insert(texture.name.clone(), texture);
            }
        }
        let Some(mut model) = model else {
            let texture = names.first().and_then(|name| textures.get(name)).ok_or("This piece has no picture.")?;
            return gen6_ui::picture_box::write_png(path, &texture.rgba, texture.width, texture.height);
        };
        if let Some(design) = design {
            give_texture(&mut model, &design);
        }
        // As in the preview: else the export cuts the shape of an eye in the pictures.
        // Without the shading of the graphics chip, the file holds the pictures of the game as they are: an import takes
        // them back.
        model.materials.iter_mut().for_each(|material| {
            material.transparent = false;
            material.gpu = None;
        });
        let pictures: Vec<&Texture> = names.iter().filter_map(|name| textures.get(name)).collect();
        std::fs::write(path, gen6_species::glb_of_model(&model, &textures, &pictures)?).map_err(|error| error.to_string())
    }

    /// Takes back a file that [`Wardrobe::export`] wrote and that was changed: the model and the pictures of a GLB or
    /// glTF file, or the picture of a PNG. Gives what changed.
    pub fn import(&self, sd: &SdCard, files: &[usize], path: &Path) -> Result<String, String> {
        if !self.has_model(files) {
            let mut bytes = self.file(*files.first().ok_or("This piece has no picture.")?)?;
            let texture = parse_textures(&bytes)?.into_iter().next().ok_or("This piece has no picture.")?;
            let rgba = gen6_ui::picture_box::read_png(path, texture.width, texture.height)?;
            bytes = replace_texture(&bytes, &texture.name, &rgba)?;
            self.store(sd, files[0], bytes)?;
            return Ok("The picture is changed.".to_string());
        }
        let images = gen6_modelport::gltf::read(path)?.images;
        self.import_model(sd, files, path)?;
        let count = self.import_pictures(sd, files, &images)?;
        Ok(format!("The model is changed, and {count} pictures."))
    }

    /// Writes a file of a piece on the SD card: the game gets it as its archive has it, compressed or not.
    fn store(&self, sd: &SdCard, file: usize, mut bytes: Vec<u8>) -> Result<(), String> {
        if lz::is_compressed(self.original(file)?) {
            bytes = lz::compress_lz11(&bytes);
        }
        sd.write(&self.path(file), &bytes).map(drop)
    }

    /// Replaces the model of a piece (the first of its files) by the one of a glTF or GLB file. The skeleton of the
    /// game stays, and a material that keeps its name keeps the place of its picture.
    fn import_model(&self, sd: &SdCard, files: &[usize], path: &Path) -> Result<(), String> {
        let &file = files.first().ok_or("This piece has no model.")?;
        let stored = self.original(file)?;
        let original = if lz::is_compressed(stored) { lz::decompress(stored)? } else { stored.to_vec() };
        let source = gen6_modelport::gltf::read(path)?;
        let bones = parse_model(&original).map_err(|_| "This piece has no model of its own: the game paints it on another piece. Change its pictures.".to_string())?.bones;
        let joints: Vec<Joint> = bones
            .iter()
            .map(|bone| Joint { name: bone.name.clone(), parent: bone.parent.and_then(|parent| bones.get(parent)).map(|parent| parent.name.clone()).unwrap_or_default(), scale: bone.scale, rot: bone.rotation.map(f64::from), trans: bone.translation })
            .collect();
        let made = gen6_modelport::trainer::trainer_model_within(&source, &original, &joints, 1.0, original.len() / 4, true)?;
        // The game loads a piece in a place of a fixed size.
        if made.len() > (original.len() * 2).max(64 * 1024) {
            return Err(format!("The new model is too big for the game ({} KB, the old one has {} KB). Use fewer polygons or smaller pictures.", made.len() / 1024, original.len() / 1024));
        }
        let mut made = gen6_core::model::normalize_for_engine(&made)?.unwrap_or(made);
        if lz::is_compressed(stored) {
            made = lz::compress_lz11(&made);
        }
        sd.write(&self.path(file), &made).map(drop)
    }

    /// Takes the pictures that have the name of a texture of the files and that differ from it. Gives the number of
    /// pictures that changed.
    fn import_pictures(&self, sd: &SdCard, files: &[usize], images: &[gen6_modelport::gltf::Image]) -> Result<usize, String> {
        let mut count = 0;
        for &file in files {
            let mut bytes = self.file(file)?;
            let mut changed = false;
            // Only the pictures that the file of the game has: an import of a model can add the shared ones to it.
            let stored = self.original(file)?;
            let game = if lz::is_compressed(stored) { lz::decompress(stored)? } else { stored.to_vec() };
            let own_names: Vec<String> = parse_textures(&game).unwrap_or_default().into_iter().map(|texture| texture.name).collect();
            for texture in parse_textures(&bytes).unwrap_or_default().into_iter().filter(|texture| own_names.contains(&texture.name)) {
                // A 3D program can add an extension or a number to a name.
                let own = |name: &str| name == texture.name || name.strip_prefix(texture.name.as_str()).is_some_and(|rest| rest.starts_with('.'));
                let Some(image) = images.iter().find(|image| own(&image.name)) else { continue };
                if (image.width, image.height) != (texture.width, texture.height) {
                    return Err(format!("The picture {} must have {} x {} pixels.", texture.name, texture.width, texture.height));
                }
                // The opacity of a picture of clothes says where the skin is. A file of an opaque material loses it:
                // the one of the game stays then.
                let mut rgba = image.rgba.clone();
                if rgba.chunks_exact(4).all(|pixel| pixel[3] == 255) {
                    rgba.chunks_exact_mut(4).zip(texture.rgba.chunks_exact(4)).for_each(|(pixel, old)| pixel[3] = old[3]);
                }
                if rgba == texture.rgba {
                    continue;
                }
                bytes = replace_texture(&bytes, &texture.name, &rgba)?;
                changed = true;
                count += 1;
            }
            if changed {
                self.store(sd, file, bytes)?;
            }
        }
        Ok(count)
    }

    /// Gives back the files of the game. Gives the number of files that were changed.
    pub fn reset(&self, sd: &SdCard, files: &[usize]) -> Result<usize, String> {
        let mut count = 0;
        for &file in files {
            if sd.read(&self.path(file)).is_some() {
                sd.remove(&self.path(file))?;
                count += 1;
            }
        }
        Ok(count)
    }

    /// The part of a piece, its models and the name of its texture.
    fn piece(&self, id: usize) -> Option<(i16, Vec<usize>, Option<String>)> {
        let places = self.places();
        let table = |at: usize| self.file(places.tables + at).ok();
        let (data, parts, designs) = (table(0)?, table(1)?, table(2)?);
        let part_number = number(&data, id * 6 + 2)?;
        let part = part_of(&parts, part_number)?;
        let (design_count, model_count) = (usize::from(*part.first()?), usize::from(*part.get(1)?));
        let models = (0..model_count)
            .filter_map(|at| number(part, 4 + (design_count + at) * 2))
            .filter(|&model| model != NO_MODEL && model >= 0)
            .map(|model| places.models + model as usize)
            .collect();
        let texture = part_of(&designs, number(&data, id * 6 + 4)?)
            .and_then(|design| number(design, 2))
            .and_then(|texture| usize::try_from(texture).ok())
            .and_then(|texture| self.names.get(&(places.textures + texture)).cloned());
        Some((part_number, models, texture))
    }

    /// The model of the hair: one model for a fringe and a hairstyle together. The game draws no hair when one of
    /// the two is missing.
    fn hair(&self, outfit: &[u8]) -> Option<(usize, Option<String>)> {
        let worn = |name: &str| {
            let field = fashion::fields(self.boy).iter().find(|field| field.name == name)?;
            let Values::Piece(first, _) = field.values else { return None };
            let at = fashion::get(outfit, field.bit, field.width).checked_sub(1)?;
            self.piece(usize::from(first) + at)
        };
        let (fringe, _, _) = worn("Fringe")?;
        let (style, _, texture) = worn("Hairstyle")?;
        Some((self.combined(&[fringe, style])?, texture))
    }

    /// The file of the model that is made of exactly these parts.
    fn combined(&self, parts: &[i16]) -> Option<usize> {
        let table = self.file(self.places().tables + MODEL_PARTS_TABLE).ok()?;
        let count = usize::try_from(number(&table, 0)?).ok()? / 2;
        (0..count.saturating_sub(1)).find_map(|model| {
            let start = usize::try_from(number(&table, model * 2)?).ok()?;
            let end = usize::try_from(number(&table, model * 2 + 2)?).ok()?;
            // The parts, then two bytes about the model.
            if end.checked_sub(start)? != parts.len() * 2 + 2 {
                return None;
            }
            let has = |part: i16| (0..parts.len()).any(|at| number(&table, start + at * 2) == Some(part));
            parts.iter().all(|&part| has(part)).then_some(self.places().models + model)
        })
    }

    /// The number of expressions of the face: the frames of the picture of the eyes.
    pub fn expressions(&self) -> usize {
        let (columns, rows) = self.frames();
        columns * rows
    }

    /// The columns and the rows of the frames of the eyes: two eyes states on the maps, eight in battle.
    fn frames(&self) -> (usize, usize) {
        if self.battle { (4, 2) } else { (2, 1) }
    }

    /// The model of the character with the pieces of an outfit and an expression of the face.
    pub fn dress(&self, outfit: &[u8], expression: usize) -> Result<(Model, HashMap<String, Texture>), String> {
        let base = parse_model(&self.file(self.places().models + NO_MODEL as usize)?)?;
        let mut whole = Model { bones: base.bones, materials: Vec::new(), meshes: Vec::new() };
        let mut textures = self.textures.clone();
        let fields = fashion::fields(self.boy);
        let value = |name: &str| fields.iter().find(|field| field.name == name).map_or(0, |field| fashion::get(outfit, field.bit, field.width));
        let dress = value("Dress") > 0;
        for field in fields {
            let Values::Piece(first, _) = field.values else { continue };
            let at = fashion::get(outfit, field.bit, field.width);
            // A dress takes the place of the top and of the bottom.
            if at == 0 || (dress && matches!(field.name, "Top" | "Bottom")) || matches!(field.name, "Stand" | "Hook") {
                continue;
            }
            let Some((part, models, texture)) = self.piece(usize::from(first) + at - 1) else { continue };
            // The fringe is in the model of the hairstyle.
            let (file, texture) = match field.name {
                "Fringe" => continue,
                "Hairstyle" => match self.hair(outfit) {
                    Some(hair) => hair,
                    None => continue,
                },
                _ => match models.first() {
                    Some(&file) => (file, texture),
                    None => continue,
                },
            };
            let bytes = self.file(file)?;
            let mut piece = parse_model(&bytes)?;
            textures.extend(parse_textures(&bytes).unwrap_or_default().into_iter().map(|texture| (texture.name.clone(), texture)));
            if let Some(texture) = texture {
                give_texture(&mut piece, &texture);
            }
            if field.name == "Face" {
                self.paint_face(&mut piece, &mut textures, outfit, part, expression);
            } else {
                paint_skin(&mut piece, &mut textures, color_of(&self.palette, self.boy, outfit, "Skin"));
            }
            // The textures of the hair are gray: the game gives them the color of the hair.
            if field.name == "Hairstyle" {
                if let Some(color) = color_of(&self.palette, self.boy, outfit, "Hair color") {
                    tint(&mut piece, &mut textures, color);
                }
            }
            // The renderer reads a transparent material as the iris of an eye, and cuts in it the shape of an eye that it
            // looks for in the whole model. The pictures of the characters are whole: without this, a character gets holes
            // (socks, shoes, arms, face).
            piece.materials.iter_mut().for_each(|material| material.transparent = false);
            add(&mut whole, piece, if field.name == "Hat accessory" { "Head" } else { "" });
        }
        Ok((whole, textures))
    }

    /// The pictures of the make-up of a face: for each worn one, how it goes on and the pictures for the eyes and
    /// for the rest of the face (the maps have one picture for the whole face). They follow the table of the models
    /// and the textures.
    fn make_up(&self, outfit: &[u8], part: i16) -> Vec<MakeUp> {
        // The field that wears a make-up, the number of its first kind and the field of its color.
        let layers: &[(&str, i16, &str)] = if self.boy {
            &[("Contact lenses", 0, "Eye color"), ("Freckles", 1, "Freckle color"), ("Beard", 2, "Beard color")]
        } else {
            &[
                ("Contact lenses", 0, "Eye color"),
                ("Mascara", 1, "Mascara color"),
                ("Eye shadow", 3, "Eye shadow color"),
                ("Cheeks", 4, "Cheek color"),
                ("Lips", 5, "Lip color"),
                ("Freckles", 6, "Freckle color"),
            ]
        };
        let fields = fashion::fields(self.boy);
        let Ok(table) = self.file(self.places().tables + MODEL_TEXTURE_TABLE) else { return Vec::new() };
        let records = make_records(&table).unwrap_or_default();
        let mut found = Vec::new();
        for &(worn, first, color) in layers {
            let Some(field) = fields.iter().find(|field| field.name == worn) else { continue };
            let value = fashion::get(outfit, field.bit, field.width) as i16;
            if value == 0 {
                continue;
            }
            let kind = first + value - 1;
            let Some(record) = records.iter().find(|record| record.part == part && record.kind == kind) else { continue };
            let name = |texture: i16| usize::try_from(texture).ok().and_then(|texture| self.names.get(&(self.places().textures + texture)).cloned());
            let color = color_of(&self.palette, self.boy, outfit, color).unwrap_or([255; 3]);
            found.push(MakeUp { blend: record.blend, color, eyes: name(record.textures[0]), skin: name(record.textures[1]) });
        }
        found
    }

    /// The textures of the face: the color of the skin and the make-up, then the frame of the expression.
    fn paint_face(&self, piece: &mut Model, textures: &mut HashMap<String, Texture>, outfit: &[u8], part: i16, expression: usize) {
        let make_up = self.make_up(outfit, part);
        let skin = color_of(&self.palette, self.boy, outfit, "Skin");
        let (columns, rows) = self.frames();
        let mut done: HashMap<String, String> = HashMap::new();
        repaint(piece, textures, |name, textures| {
            if let Some(new) = done.get(name) {
                return Some(new.clone());
            }
            let mut copy = textures.get(name)?.clone();
            // The picture of the eyes ends with _0 and the one of the rest of the face with _1; the maps have one picture.
            let rest = name.ends_with("_1");
            if let (Some(skin), Some(mask)) = (skin, mask_of(textures, name)) {
                multiply(&mut copy, mask, skin);
            }
            for layer in &make_up {
                let Some(picture) = if rest { &layer.skin } else { &layer.eyes }.as_ref().and_then(|name| textures.get(name)) else { continue };
                match layer.blend {
                    BLEND_COLOR_MULTIPLY => multiply(&mut copy, picture, layer.color),
                    BLEND_PICTURE => blend(&mut copy, picture, None),
                    _ => blend(&mut copy, picture, Some(layer.color)),
                }
            }
            // The maps have one picture for the face, and the battles one for the eyes.
            if !rest {
                let (right, down) = ((expression % columns) * copy.width / columns, (expression / columns % rows) * copy.height / rows);
                shift(&mut copy, right, down);
            }
            copy.name = format!("{name}#face");
            let new = copy.name.clone();
            textures.insert(new.clone(), copy);
            done.insert(name.to_string(), new.clone());
            Some(new)
        });
    }
}

/// The color that an outfit has in a field of colors, among the colors of `palette` (see `fashion::game_colors`).
fn color_of(palette: &[u8], boy: bool, outfit: &[u8], name: &str) -> Option<[u8; 3]> {
    let field = fashion::fields(boy).iter().find(|field| field.name == name)?;
    let Values::Color(colors) = field.values else { return None };
    let value = fashion::get(outfit, field.bit, field.width);
    if value >= colors.len() {
        return None;
    }
    let own = fashion::color_slot(boy, name).and_then(|slot| palette.get((slot + value) * 3..(slot + value + 1) * 3));
    Some(own.map_or(colors[value], |color| [color[0], color[1], color[2]]))
}

/// Gives each texture of the materials of a piece to `paint`, and gives the materials the name that it returns.
fn repaint(piece: &mut Model, textures: &mut HashMap<String, Texture>, mut paint: impl FnMut(&str, &mut HashMap<String, Texture>) -> Option<String>) {
    for material in &mut piece.materials {
        if let Some(new) = paint(&material.texture, textures) {
            let old = std::mem::replace(&mut material.texture, new);
            for unit in &mut material.units {
                if unit.texture == old {
                    unit.texture.clone_from(&material.texture);
                }
            }
        }
    }
}

/// The picture that says where the skin of a texture is: its alpha.
fn mask_of<'a>(textures: &'a HashMap<String, Texture>, name: &str) -> Option<&'a Texture> {
    textures.get(&format!("{name}_m")).or_else(|| textures.get(&format!("{name}m")))
}

/// Puts a color over a texture where the alpha of the mask says it. The two pictures have the same layout.
fn multiply(texture: &mut Texture, mask: &Texture, color: [u8; 3]) {
    if (texture.width, texture.height) != (mask.width, mask.height) {
        return;
    }
    for (pixel, mask) in texture.rgba.chunks_exact_mut(4).zip(mask.rgba.chunks_exact(4)) {
        let part = u32::from(mask[3]);
        for (value, color) in pixel.iter_mut().zip(color) {
            let factor = 255 * (255 - part) + u32::from(color) * part;
            *value = (u32::from(*value) * factor / (255 * 255)) as u8;
        }
    }
}

/// Puts a picture over a texture where its alpha says it, with its own colors or with one color. The two pictures
/// have the same layout.
fn blend(texture: &mut Texture, picture: &Texture, color: Option<[u8; 3]>) {
    if (texture.width, texture.height) != (picture.width, picture.height) {
        return;
    }
    for (pixel, over) in texture.rgba.chunks_exact_mut(4).zip(picture.rgba.chunks_exact(4)) {
        let part = u16::from(over[3]);
        for (channel, value) in pixel.iter_mut().take(3).enumerate() {
            let top = u16::from(color.map_or(over[channel], |color| color[channel]));
            *value = ((u16::from(*value) * (255 - part) + top * part) / 255) as u8;
        }
    }
}

/// Moves the picture to the left and up, around its edges: the frame at this place comes first.
fn shift(texture: &mut Texture, right: usize, down: usize) {
    let (width, height) = (texture.width, texture.height);
    let old = texture.rgba.clone();
    for y in 0..height {
        for x in 0..width {
            let from = ((y + down) % height * width + (x + right) % width) * 4;
            texture.rgba[(y * width + x) * 4..][..4].copy_from_slice(&old[from..from + 4]);
        }
    }
}

/// The color of the skin on the textures of a piece that have a mask.
fn paint_skin(piece: &mut Model, textures: &mut HashMap<String, Texture>, skin: Option<[u8; 3]>) {
    let Some(skin) = skin else { return };
    repaint(piece, textures, |name, textures| {
        let mut copy = textures.get(name)?.clone();
        multiply(&mut copy, mask_of(textures, name)?, skin);
        copy.name = format!("{name}#skin");
        let new = copy.name.clone();
        textures.insert(new.clone(), copy);
        Some(new)
    });
}

/// Gives the materials of a piece copies of their textures with a color over them.
fn tint(piece: &mut Model, textures: &mut HashMap<String, Texture>, color: [u8; 3]) {
    repaint(piece, textures, |name, textures| {
        let mut copy = textures.get(name)?.clone();
        for pixel in copy.rgba.chunks_exact_mut(4) {
            for (value, color) in pixel.iter_mut().zip(color) {
                *value = (u16::from(*value) * u16::from(color) / 255) as u8;
            }
        }
        copy.name = format!("{name}#color");
        let new = copy.name.clone();
        textures.insert(new.clone(), copy);
        Some(new)
    });
}

/// The part of the name of a texture that says which piece it is for: all the parts but the design at the end.
fn kind_of(texture: &str) -> &str {
    texture.rsplit_once('_').map_or(texture, |(kind, _)| kind)
}

/// Gives the materials of a piece the texture of the chosen design.
fn give_texture(piece: &mut Model, texture: &str) {
    let kind = kind_of(texture);
    // A piece with one texture takes the design, whatever its name.
    let only = piece.materials.len() == 1;
    for material in &mut piece.materials {
        if only || kind_of(&material.texture) == kind {
            let old = std::mem::replace(&mut material.texture, texture.to_string());
            for unit in &mut material.units {
                if unit.texture == old {
                    unit.texture = texture.to_string();
                }
            }
        }
    }
}

/// Puts the meshes of a piece on the skeleton of the whole model. The joints are found by their names. `holder` is the bone that holds a
/// piece without joints of the character (the glasses on a hat); without it, the first bone of the model holds the piece.
fn add(whole: &mut Model, piece: Model, holder: &str) {
    let holder = whole.bones.iter().position(|bone| bone.name == holder).unwrap_or(0);
    // A piece has bones of its own (a ponytail, a skirt, the strap of a bag): they go on the bone that holds them.
    let mut joints: Vec<u16> = Vec::with_capacity(piece.bones.len());
    for bone in &piece.bones {
        let known = whole.bones.iter().position(|other| other.name == bone.name);
        joints.push(known.unwrap_or_else(|| {
            // The first bone of a file holds the whole file, and it has the name of the file.
            let Some(parent) = bone.parent else { return holder };
            let parent = joints.get(parent).map_or(holder, |&at| usize::from(at));
            whole.bones.push(Bone { parent: Some(parent), ..bone.clone() });
            whole.bones.len() - 1
        }) as u16);
    }
    let materials = whole.materials.len();
    whole.materials.extend(piece.materials);
    for mut mesh in piece.meshes {
        mesh.material += materials;
        for vertex in &mut mesh.vertices {
            for bone in &mut vertex.bones {
                *bone = joints.get(usize::from(*bone)).copied().unwrap_or(0);
            }
        }
        whole.meshes.push(mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the dump: every piece that a new player wears follows a bone of the character, not the ground.
    #[test]
    fn every_piece_follows_the_character() {
        let Some(dump) = std::env::var("GEN6_DUMP").ok().and_then(|path| Dump::open(&path).ok()).filter(|dump| dump.game().is_x_y()) else { return };
        for boy in [true, false] {
            let wardrobe = Wardrobe::open(&dump, None, boy, true).unwrap();
            let (model, _) = wardrobe.dress(&fashion::game_outfit(boy, fashion::Clothes::Start), 0).unwrap();
            for mesh in &model.meshes {
                let name = &model.materials[mesh.material].name;
                assert!(mesh.vertices.iter().all(|v| (0..4).all(|k| v.weights[k] <= 0.0 || v.bones[k] != 0)), "{name} stays on the ground");
            }
        }
    }

    /// A picture that is exported, changed and imported is in the file of the SD card, and Reset removes it.
    #[test]
    fn the_pictures_of_a_piece_go_out_and_come_back() {
        let Ok(path) = std::env::var("GEN6_DUMP") else { return };
        let Ok(dump) = Dump::open(&path) else { return };
        if !dump.game().is_x_y() {
            return;
        }
        let base = std::env::temp_dir().join("gen6_wardrobe_test");
        let (card, folder) = (base.join("card"), base.join("folder"));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&card).unwrap();
        let sd = SdCard::open(card.to_str().unwrap()).unwrap();
        let wardrobe = Wardrobe::open(&dump, Some(&sd), false, false).unwrap();
        let outfit = fashion::first_outfit(false);
        let face = fashion::fields(false).iter().find(|field| field.name == "Face").unwrap();
        let files = wardrobe.files(&outfit, face);
        let path = folder.join("face.glb");
        wardrobe.export(&files, &path).unwrap();
        let images = gen6_modelport::gltf::read(&path).unwrap().images;
        assert_eq!(wardrobe.import_pictures(&sd, &files, &images).unwrap(), 0, "the same pictures change nothing");
        assert!(wardrobe.import(&sd, &files, &path).unwrap().starts_with("The model is changed"));
        // Every worn piece of the two characters goes out and comes back without a change of its pictures.
        for boy in [false, true] {
            for battle in [false, true] {
                let wardrobe = Wardrobe::open(&dump, Some(&sd), boy, battle).unwrap();
                let outfit = fashion::first_outfit(boy);
                for field in fashion::fields(boy) {
                    let files = wardrobe.files(&outfit, field);
                    if files.is_empty() || !wardrobe.has_model(&files) {
                        continue;
                    }
                    let path = folder.join("piece.glb");
                    wardrobe.export(&files, &path).unwrap();
                    let images = gen6_modelport::gltf::read(&path).unwrap().images;
                    let changed = wardrobe.import_pictures(&sd, &files, &images).unwrap();
                    assert_eq!(changed, 0, "{} boy {boy} battle {battle}", field.name);
                }
            }
        }
        assert!(wardrobe.reset(&sd, &files).unwrap() >= 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
