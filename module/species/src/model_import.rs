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

//! The import of a 3D model (glTF or GLB) for a species or a form of a pack, and the return to the model that the pack shipped.
//!
//! The work runs in a thread: the conversion and the writing of all the model files of the packs take some seconds.

use gen6_core::model::Texture;
use gen6_core::{Dump, Garc, SdCard};
use gen6_modelport::convert::{Templates, POOL};
use gen6_modelport::files::TemplatePacks;
use gen6_pack::pack::ModelRef;
use gen6_pack::{Library, Ref};
use std::path::PathBuf;

/// The species whose packs the imported models follow: Pikachu.
const TEMPLATE: u32 = 25;

/// What the user asked for.
pub enum Request {
    /// Replaces the model by the one in a glTF file.
    Import { file: PathBuf, species: Ref, form: u16, model_name: String, scale: f64 },
    /// Keeps a picture of a model of the game that the user painted again (`None` goes back to the picture of the game).
    Picture { picture: gen6_pack::library::ModelPicture, rgba: Option<Vec<u8>> },
    /// Replaces only the motions of a model by the animations of a glTF file with the same skeleton.
    Motions { file: PathBuf, owner: Owner },
    /// Changes one motion of a model: its speed, its size, its loop, a sway, the motion of another place.
    ChangeMotion { owner: Owner, battle: bool, index: usize, change: gen6_modelport::edit::Edit, bones: String },
    /// Puts the model that the pack shipped back.
    Reset { species: Ref, form: u16 },
    /// Replaces a model of a species of the game (`slot` 0 is the normal model).
    ImportGame { file: PathBuf, species: u16, slot: u8, model_name: String, scale: f64 },
    /// Puts the model of the game back.
    ResetGame { species: u16, slot: u8 },
    /// Keeps the glow of the attacks on (or off) while a model of a species of the game waits.
    Glow { species: u16, slot: u8, on: bool },
    /// Changes the settings file of a model of a species of the game (`None` puts the file of the game back).
    Settings { species: u16, slot: u8, edit: Option<gen6_pack::library::ModelEdit> },
    /// The same for a model of a species of a pack: the change goes into the files of the model.
    PackSettings { owner: Owner, edit: gen6_pack::library::ModelEdit },
}

/// A file of the model archive, decompressed.
fn game_file(archive: &Garc, id: usize) -> Result<Vec<u8>, String> {
    archive.first_file_decompressed(id).ok_or_else(|| format!("The file {id} of the model archive is missing."))
}

/// The first file of the first model of a species of the game: the list of the models says where it is.
fn first_file(archive: &Garc, species: u32) -> Result<usize, String> {
    let list = archive.first_file(0).ok_or("The list of the models is missing.")?;
    let at = (species as usize - 1) * 4;
    let entry = list.get(at..at + 4).ok_or("The list of the models is cut.")?;
    Ok(gen6_core::game::Game::model_file(u16::from_le_bytes([entry[0], entry[1]]) as usize))
}

/// The templates that the importer clones the materials and the packs from, read from the archive of the game.
fn templates(archive: &Garc) -> Result<(Templates, TemplatePacks), String> {
    let base = first_file(archive, TEMPLATE)?;
    let pool: Vec<Vec<u8>> = POOL.iter().map(|&species| game_file(archive, first_file(archive, species)?)).collect::<Result<_, _>>()?;
    let templates = Templates::open(&game_file(archive, base)?, &pool, &game_file(archive, base + 5)?, &game_file(archive, base + 6)?)?;
    let packs = TemplatePacks { face: game_file(archive, base + 1)?, battle: game_file(archive, base + 5)?, amie: game_file(archive, base + 6)?, setting: game_file(archive, base + 7)? };
    Ok((templates, packs))
}

/// The places of the model, of its pictures and of its shiny pictures among the files of a model.
const SHAPE: usize = 0;
const PICTURES: usize = 2;
const SHINY_PICTURES: usize = 3;

/// The most that two pictures of the same material can differ (the mean difference of a color, 0 to 255) so that the new one still
/// takes the shiny colors of the old one: another art keeps its own colors.
const MOST_DIFFERENCE: u64 = 24;

/// The files of a model that was there: the model, the pictures and the shiny pictures.
struct Colours {
    model: Vec<u8>,
    pictures: Vec<u8>,
    shiny: Vec<u8>,
}

/// The pictures of a file of pictures of a model.
fn pictures(file: &[u8]) -> Result<(Vec<u8>, Vec<Texture>), String> {
    let inside = gen6_modelport::pc::entries(file)?.first().ok_or("A file of pictures is empty.")?.to_vec();
    let found = gen6_core::model::parse_textures(&inside)?;
    Ok((inside, found))
}

/// The picture with another size: each pixel takes the nearest pixel of the picture.
fn resized(picture: &Texture, width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let at = ((y * picture.height / height) * picture.width + x * picture.width / width) * 4;
            out.extend_from_slice(&picture.rgba[at..at + 4]);
        }
    }
    out
}

/// The rows of a picture from the last one to the first one.
fn upside_down(rgba: &[u8], width: usize) -> Vec<u8> {
    rgba.chunks(width * 4).rev().flatten().copied().collect()
}

/// How much two pictures of the same size differ.
fn distance(a: &[u8], b: &[u8]) -> u64 {
    a.iter().zip(b).map(|(x, y)| u64::from(x.abs_diff(*y))).sum()
}

/// The name of the picture of each material of the model of a file.
fn material_pictures(file: &[u8]) -> Result<Vec<(String, String)>, String> {
    let inside = gen6_modelport::pc::entries(file)?.first().ok_or("A model file is empty.")?.to_vec();
    let model = gen6_core::model::parse_model(&inside)?;
    Ok(model.materials.into_iter().map(|m| (m.name, m.texture.trim_end_matches(".tga").to_string())).collect())
}

/// Gives the new files the shiny colors of a model that was there. The picture of a material of the new model takes the colors of the
/// picture of the material with the same name, when this one has other colors when shiny and looks like the new picture. Gives the
/// number of pictures that took them.
fn keep_shiny(files: &mut [Vec<u8>], before: &Colours) -> Result<usize, String> {
    let new_materials = material_pictures(files.get(SHAPE).ok_or("The model has no shape.")?)?;
    let old_materials = material_pictures(&before.model)?;
    let (mut shiny, new) = pictures(files.get(SHINY_PICTURES).ok_or("The model has no shiny pictures.")?)?;
    let (_, normal) = pictures(&before.pictures)?;
    let (_, old) = pictures(&before.shiny)?;
    let mut kept = 0;
    for picture in &new {
        // The name that the model before gave to the picture of a material that the new model draws with this picture.
        let names = new_materials.iter().filter(|(_, used)| *used == picture.name);
        let found = names.filter_map(|(material, _)| old_materials.iter().find(|(name, _)| name == material)).find_map(|(_, name)| {
            Some((normal.iter().find(|t| t.name == *name)?, old.iter().find(|t| t.name == *name)?))
        });
        let Some((plain, coloured)) = found else { continue };
        // A picture that is the same when shiny (the eyes) stays the new one.
        if (plain.width, plain.height) == (coloured.width, coloured.height) && plain.rgba == coloured.rgba {
            continue;
        }
        // A file of the pictures can keep its rows in the other order: the normal picture tells.
        let like_new = resized(plain, picture.width, picture.height);
        let (straight, turned) = (distance(&picture.rgba, &like_new), distance(&picture.rgba, &upside_down(&like_new, picture.width)));
        let flipped = turned < straight;
        if straight.min(turned) / picture.rgba.len().max(1) as u64 > MOST_DIFFERENCE {
            continue;
        }
        let mut colours = resized(coloured, picture.width, picture.height);
        if flipped {
            colours = upside_down(&colours, picture.width);
        }
        shiny = gen6_core::model::replace_texture(&shiny, &picture.name, &colours)?;
        kept += 1;
    }
    if kept > 0 {
        files[SHINY_PICTURES] = gen6_modelport::pc::pack(&[shiny]);
    }
    Ok(kept)
}

/// The files of a model of the game that hold its colors.
#[cfg(test)]
fn game_colours(archive: &Garc, species: u32, slot: usize) -> Result<Colours, String> {
    let base = first_file(archive, species)? + slot * 8;
    Ok(Colours { model: game_file(archive, base + SHAPE)?, pictures: game_file(archive, base + PICTURES)?, shiny: game_file(archive, base + SHINY_PICTURES)? })
}

/// The model that an import of animations goes to.
pub enum Owner {
    /// A model of the packs (a species or a form that Studio added, or a form of a species of the game).
    Pack { species: Ref, form: u16, model_name: String },
    /// A model of a species of the game.
    Game { species: u16, slot: u8 },
}

/// The files of the models that a model of the packs or of the game has: the models of the packs first (the newest first), then
/// the model of the game. The first one is the model that the game shows.
fn files_before(library: &Library, archive: &Garc, owner: &Owner) -> Vec<Vec<Vec<u8>>> {
    let of_game = |species: u32, slot: usize| -> Option<Vec<Vec<u8>>> {
        let base = first_file(archive, species).ok()? + slot * 8;
        (0..8).map(|k| game_file(archive, base + k).ok()).collect()
    };
    let mut found = Vec::new();
    match owner {
        Owner::Game { species, slot } => {
            for pack in library.packs.iter().rev() {
                for replacement in pack.replacements.iter().filter(|r| r.species == *species && r.slot == *slot) {
                    found.extend(pack.read_model(&replacement.model).ok());
                }
            }
            found.extend(of_game(u32::from(*species), usize::from(*slot)));
        }
        Owner::Pack { species, form, .. } => {
            for pack in library.packs.iter().rev() {
                let own = match (species, *form) {
                    (Ref::Key(name), 0) => pack.species.iter().find(|s| s.name == *name).map(|s| Some(&s.model)),
                    _ => pack.forms.iter().find(|f| f.species == *species && f.form == *form).map(|f| f.model.as_ref()),
                };
                match own.flatten() {
                    Some(ModelRef::File { file }) => found.extend(pack.read_model(file).ok()),
                    Some(ModelRef::Native { native }) => found.extend(of_game(u32::from(*native), 0)),
                    None => {}
                }
            }
            if let Ref::Game(number) = species {
                found.extend(of_game(u32::from(*number), usize::from(*form)));
            }
        }
    }
    found
}

/// The colors of the models that the target of an import has.
fn colours_before(library: &Library, archive: &Garc, request: &Request) -> Vec<Colours> {
    let owner = match request {
        Request::ImportGame { species, slot, .. } => Owner::Game { species: *species, slot: *slot },
        Request::Import { species, form, model_name, .. } => Owner::Pack { species: species.clone(), form: *form, model_name: model_name.clone() },
        _ => return Vec::new(),
    };
    let of_files = |files: Vec<Vec<u8>>| Some(Colours { model: files.get(SHAPE)?.clone(), pictures: files.get(PICTURES)?.clone(), shiny: files.get(SHINY_PICTURES)?.clone() });
    files_before(library, archive, &owner).into_iter().filter_map(of_files).collect()
}

/// Writes the files of a model in the packs.
fn write_owner(library: &mut Library, sd: &SdCard, owner: &Owner, files: Vec<Vec<u8>>) -> Result<(), String> {
    match owner {
        Owner::Pack { species, form, model_name } => library.set_form_model(sd, species, *form, Some(files), model_name),
        Owner::Game { species, slot } => library.replace_game_model(sd, *species, *slot, Some(files)),
    }
}

/// Writes the numbers and the colors of `edit` in the files of a model.
fn apply_settings(files: &mut [Vec<u8>], edit: &gen6_pack::library::ModelEdit) -> Result<(), String> {
    let settings = gen6_core::model_settings::FILE_OFFSET;
    let original = files.get(settings).ok_or("The model has no settings.")?;
    if edit.numbers.is_some() || edit.colors.is_some() {
        files[settings] = gen6_core::model_settings::rewrite(original, edit.numbers.as_ref(), edit.colors.as_deref())?;
    }
    if let Some(base) = edit.base_colors.as_ref().filter(|b| !b.is_empty()) {
        let changes: Vec<(String, u8, [u8; 3])> = base.iter().map(|c| (c.material.clone(), c.constant, c.rgb)).collect();
        let (_, resources) = gen6_core::bundle::split(&files[0])?;
        let model = gen6_core::model_colors::write(resources.first().ok_or("The file of the model is empty.")?, &changes)?;
        files[0] = gen6_core::bundle::replace_part_with(&files[0], 0, &model, 1)?;
    }
    if let Some(shadow) = edit.shadow {
        let (_, resources) = gen6_core::bundle::split(&files[0])?;
        let model = gen6_core::shading::write(resources.first().ok_or("The file of the model is empty.")?, shadow)?;
        files[0] = gen6_core::bundle::replace_part_with(&files[0], 0, &model, 1)?;
    }
    Ok(())
}

/// The places of the motion files among the files of a model.
const MOTION_FILES: [(usize, bool); 2] = [(5, true), (6, false)];

/// Replaces the motions of a model by the animations of a glTF file. Gives the files and the names of the motions that changed.
fn with_motions(mut files: Vec<Vec<u8>>, source: &gen6_modelport::gltf::Source) -> Result<(Vec<Vec<u8>>, Vec<String>), String> {
    let mut changed = Vec::new();
    for (place, battle) in MOTION_FILES {
        let file = files.get(place).ok_or("The model has no motions.")?;
        let prefix = if battle { "Battle · " } else { "Pokémon-Amie · " };
        if !source.animations.iter().any(|a| a.name.rsplit('|').next().is_some_and(|n| n.starts_with(prefix))) {
            continue;
        }
        let mut entries: Vec<Vec<u8>> = gen6_modelport::pc::entries(file)?.into_iter().map(<[u8]>::to_vec).collect();
        let first = entries.first_mut().ok_or("A motion file of the model is empty.")?;
        let merged = gen6_modelport::merge::merge(first, source, battle)?;
        if !merged.changed.is_empty() {
            *first = merged.bytes;
            files[place] = gen6_modelport::pc::pack(&entries);
            changed.extend(merged.changed);
        }
    }
    Ok((files, changed))
}

/// Does the work and writes everything on the SD card (the pack, the registry, the table and the model files of the plugin).
pub fn run(sd_root: &str, dump_root: &str, request: &Request) -> Result<String, String> {
    let sd = SdCard::open(sd_root)?;
    let dump = Dump::open(dump_root)?;
    let mut library = Library::open(&sd)?;
    let message = match request {
        Request::Import { file, model_name, scale, .. } | Request::ImportGame { file, model_name, scale, .. } => {
            let source = gen6_modelport::gltf::read(file)?;
            // The normal maps: what the user can fix is said before anything is written.
            let issues = gen6_modelport::relief::check(&source);
            let errors: Vec<&str> = issues.iter().filter(|i| i.is_error).map(|i| i.message.as_str()).collect();
            if !errors.is_empty() {
                return Err(errors.join(" "));
            }
            let notes: Vec<&str> = issues.iter().map(|i| i.message.as_str()).collect();
            let archive = Garc::open(&dump.archive(8))?;
            let (templates, packs) = templates(&archive)?;
            let mut files = gen6_modelport::files::model_files(&source, &templates, &packs, model_name, *scale)?;
            // A file that names its shiny pictures has its own shiny colors. Else they come from the model that was there, when the
            // names fit.
            let own = source.materials.iter().any(|material| material.shiny_image.is_some());
            let mut kept = 0;
            for before in colours_before(&library, &archive, request).into_iter().filter(|_| !own) {
                // A model before that cannot be read gives no colors: the import goes on.
                kept = keep_shiny(&mut files, &before).unwrap_or(0);
                if kept > 0 {
                    break;
                }
            }
            match request {
                Request::Import { species, form, model_name, .. } => library.set_form_model(&sd, species, *form, Some(files), model_name)?,
                Request::ImportGame { species, slot, .. } => library.replace_game_model(&sd, *species, *slot, Some(files))?,
                _ => unreachable!(),
            }
            let colours = match kept {
                _ if own => "The shiny colors are the ones of the file.".to_string(),
                0 => "Its shiny colors are the normal ones: no picture of the model before has the same name.".to_string(),
                kept => format!("The shiny colors of the model before were kept ({kept} picture(s))."),
            };
            let notes = if notes.is_empty() { String::new() } else { format!(" Check: {}", notes.join(" ")) };
            format!("Imported {}. {colours}{notes}", file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
        }
        Request::Motions { file, owner } => {
            let source = gen6_modelport::gltf::read(file)?;
            let archive = Garc::open(&dump.archive(8))?;
            let files = files_before(&library, &archive, owner).into_iter().next().ok_or("This model was not found.")?;
            let (files, changed) = with_motions(files, &source)?;
            if changed.is_empty() {
                return Ok("Nothing changed: no animation of the file differs from a motion of this model. The animations have the names of the motions, as in an exported file.".to_string());
            }
            write_owner(&mut library, &sd, owner, files)?;
            format!("{} motion(s) changed: {}.", changed.len(), changed.join(", "))
        }
        Request::ChangeMotion { owner, battle, index, change, bones } => {
            let archive = Garc::open(&dump.archive(8))?;
            let mut files = files_before(&library, &archive, owner).into_iter().next().ok_or("This model was not found.")?;
            let place = MOTION_FILES.iter().find(|m| m.1 == *battle).map_or(5, |m| m.0);
            let file = files.get(place).ok_or("The model has no motions.")?;
            let mut entries: Vec<Vec<u8>> = gen6_modelport::pc::entries(file)?.into_iter().map(<[u8]>::to_vec).collect();
            let first = entries.first_mut().ok_or("A motion file of the model is empty.")?;
            *first = gen6_modelport::edit::edit(first, *index, *change, bones)?;
            files[place] = gen6_modelport::pc::pack(&entries);
            write_owner(&mut library, &sd, owner, files)?;
            format!("{} is changed.", gen6_modelport::animate::motion_name(*battle, *index))
        }
        Request::Reset { species, form } => {
            library.set_form_model(&sd, species, *form, None, "")?;
            "The first model is back.".to_string()
        }
        Request::ResetGame { species, slot } => {
            // When the pack has no replacement any more, the files on the SD card may still be from an earlier write: they are written again.
            match library.replace_game_model(&sd, *species, *slot, None) {
                Err(message) if message.starts_with("This is already") => {}
                other => other?,
            }
            "The model of the game is back.".to_string()
        }
        Request::Glow { species, slot, on } => {
            library.set_glow(*species, i16::from(*slot), *on);
            if *on { "The glow stays on while the Pokémon waits.".to_string() } else { "The glow is only in the attacks again.".to_string() }
        }
        Request::Picture { picture, rgba } => {
            let message = if rgba.is_some() { "The picture is written." } else { "The picture of the game is back." };
            library.set_model_picture(&sd, picture.clone(), rgba.clone())?;
            library.apply_models(&sd, &dump)?;
            return Ok(message.to_string());
        }
        Request::PackSettings { owner, edit } => {
            let archive = Garc::open(&dump.archive(8))?;
            let mut files = files_before(&library, &archive, owner).into_iter().next().ok_or("This model was not found.")?;
            apply_settings(&mut files, edit)?;
            write_owner(&mut library, &sd, owner, files)?;
            "The settings are written.".to_string()
        }
        Request::Settings { species, slot, edit } => {
            let message = if edit.is_some() { "The settings are written." } else { "The settings of the game are back." };
            library.set_model_edit(*species, *slot, edit.clone());
            // Only the models change: the other files of the packs are not written again.
            library.apply_models(&sd, &dump)?;
            return Ok(message.to_string());
        }
    };
    library.apply(&sd, &dump)?;
    Ok(message)
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_pack::pack::{self, Pack, PackSpecies};

    struct VecFiles(Vec<Vec<u8>>);

    impl crate::model_tab::Files for VecFiles {
        fn get(&self, id: usize) -> Option<std::borrow::Cow<'_, [u8]>> {
            self.0.get(id).map(|f| std::borrow::Cow::Borrowed(f.as_slice()))
        }
    }

    /// With the dump of the game: animations that do not change a model leave it, and a changed one changes its motion file only.
    #[test]
    fn the_motions_of_an_export_change_nothing() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let archive = Garc::open(&Dump::open(&dump_root).unwrap().archive(8)).unwrap();
        let base = first_file(&archive, 25).unwrap();
        let files: Vec<Vec<u8>> = (0..8).map(|k| game_file(&archive, base + k).unwrap()).collect();
        let glb = crate::model_tab::glb_of_files(&VecFiles(files.clone()), 25, 0, 0).unwrap();
        // The add-on of Blender reads the shiny pictures and the shadows that the file keeps.
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json = std::str::from_utf8(&glb[20..20 + length]).unwrap();
        assert!(json.contains("\"gen6_shiny\":") && json.contains("\"gen6_shadow\":[") && json.contains("\"gen6_lit\":") && json.contains("\"gen6_shiny_shade\":"));
        if let Ok(path) = std::env::var("GEN6_GLB_OUT") {
            std::fs::write(path, &glb).unwrap();
        }
        let source = gen6_modelport::gltf::read_bytes(&glb, None).unwrap();
        // The shiny pictures that the file names are the shiny pictures of an import.
        let (templates, packs) = templates(&archive).unwrap();
        let imported = gen6_modelport::files::model_files(&source, &templates, &packs, "pm0025_80", 1.0).unwrap();
        assert!(imported[PICTURES] != imported[SHINY_PICTURES], "the shiny pictures are the ones of the file");
        // A file that was made from nothing, with its own shiny picture.
        if let Ok(path) = std::env::var("GEN6_GLB_IN") {
            let made = gen6_modelport::gltf::read(std::path::Path::new(&path)).unwrap();
            assert!(made.materials.iter().any(|m| m.shiny_image.is_some()));
            let files = gen6_modelport::files::model_files(&made, &templates, &packs, "pm0025_81", 1.0).unwrap();
            assert!(files[PICTURES] != files[SHINY_PICTURES]);
        }
        let (after, changed) = with_motions(files.clone(), &source).unwrap();
        assert!(changed.is_empty(), "{changed:?}");
        assert!(after == files);
        // A motion that moves a bone differently.
        let mut edited = source.clone();
        let animation = edited.animations.iter_mut().find(|a| a.name == "Battle · Idle A").unwrap();
        let waist = source.nodes.iter().position(|n| n.name == "Waist").unwrap();
        let channel = animation.channels.iter_mut().find(|c| c.node == waist && c.path == gen6_modelport::gltf::Path3::Translation).unwrap();
        channel.values.chunks_mut(3).for_each(|v| v[1] += 3.0);
        let (after, changed) = with_motions(files.clone(), &edited).unwrap();
        assert_eq!(changed, ["Battle · Idle A"]);
        for k in 0..8 {
            assert_eq!(after[k] == files[k], k != 5, "file {k}");
        }
    }

    /// With the dump of the game: a change of a motion of a species of the game is written in the packs.
    #[test]
    fn a_changed_motion_is_written() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let root = std::env::temp_dir().join(format!("gen6_changed_motion_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sd")).unwrap();
        let sd = SdCard::open(root.join("sd").to_str().unwrap()).unwrap();
        let change = gen6_modelport::edit::Edit::Speed(2.0);
        let request = Request::ChangeMotion { owner: Owner::Game { species: 25, slot: 0 }, battle: true, index: 0, change, bones: String::new() };
        let message = run(sd.root().to_str().unwrap(), &dump_root, &request).unwrap();
        assert!(message.ends_with("is changed."), "{message}");
        let archive = Garc::open(&Dump::open(&dump_root).unwrap().archive(8)).unwrap();
        let library = Library::open(&sd).unwrap();
        let files = files_before(&library, &archive, &Owner::Game { species: 25, slot: 0 }).remove(0);
        let frames = |file: &[u8]| {
            let data = gen6_modelport::pc::entries(file).unwrap()[0].to_vec();
            gen6_core::motion::MotionPack::parse(&data).unwrap().motion(0).unwrap().frames
        };
        let base = first_file(&archive, 25).unwrap();
        let before = frames(&game_file(&archive, base + 5).unwrap());
        assert_eq!(frames(&files[5]), (f32::from(before) / 2.0).round() as u16);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn rotation_matrix(e: [f32; 3]) -> [[f32; 3]; 3] {
        let (cx, sx, cy, sy, cz, sz) = (e[0].cos(), e[0].sin(), e[1].cos(), e[1].sin(), e[2].cos(), e[2].sin());
        let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
        let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
        let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
        let mul = |a: [[f32; 3]; 3], b: [[f32; 3]; 3]| -> [[f32; 3]; 3] { std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum())) };
        mul(rz, mul(ry, rx))
    }

    /// With the dump of the game: a painted picture of a model of the game goes in the file of its pictures on the SD card,
    /// the other pictures stay, and the reset gives the picture of the game back.
    #[test]
    fn a_painted_picture_is_written_in_the_file_of_the_model() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let root = std::env::temp_dir().join(format!("gen6_painted_picture_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sd")).unwrap();
        let sd = SdCard::open(root.join("sd").to_str().unwrap()).unwrap();
        let archive = Garc::open(&Dump::open(&dump_root).unwrap().archive(8)).unwrap();
        let before = game_colours(&archive, 6, 0).unwrap();
        let (_, normal) = pictures(&before.pictures).unwrap();
        let texture = &normal[normal.len() - 1];
        let red: Vec<u8> = [255, 0, 0, 255].repeat(texture.width * texture.height);
        let picture = gen6_pack::library::ModelPicture { species: 6, slot: 0, shiny: false, name: texture.name.clone() };
        let run_with = |rgba| run(sd.root().to_str().unwrap(), &dump_root, &Request::Picture { picture: picture.clone(), rgba });
        run_with(Some(red)).unwrap();
        assert!(Library::open(&sd).unwrap().model_picture(6, 0, false, &texture.name).is_some());
        let id = first_file(&archive, 6).unwrap() + PICTURES;
        let written = std::fs::read(sd.models_folder().join(format!("{id}.pc"))).unwrap();
        let (_, now) = pictures(&written[4..]).unwrap();
        for (old, new) in normal.iter().zip(&now) {
            if old.name == texture.name {
                assert!(new.rgba[0] > 240 && new.rgba[1] < 16, "{:?}", &new.rgba[..4]);
            } else {
                assert!(old.rgba == new.rgba, "{} changed", old.name);
            }
        }
        run_with(None).unwrap();
        assert!(!sd.models_folder().join(format!("{id}.pc")).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// With the dump: a file without shiny pictures, imported over a model of the game, keeps the shiny colors of that model.
    #[test]
    fn an_imported_model_keeps_its_shiny_colours() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&dump_root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let (templates, packs) = templates(&archive).unwrap();
        for species in [25u32, 252, 6] {
            let glb = crate::model_tab::glb_of_game_model(&archive, species as usize).unwrap();
            let mut source = gen6_modelport::gltf::read_bytes(&glb, None).unwrap();
            // A file of another program: it names no shiny picture.
            source.materials.iter_mut().for_each(|material| material.shiny_image = None);
            let mut files = gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap();
            assert!(files[PICTURES] == files[SHINY_PICTURES], "without shiny pictures the shiny colors are the normal ones");
            let before = game_colours(&archive, species, 0).unwrap();
            let kept = keep_shiny(&mut files, &before).unwrap();
            assert!(kept > 0, "{species}: no picture kept its colors");
            assert!(files[PICTURES] != files[SHINY_PICTURES], "{species}");
            // Each picture that has other colors when shiny is now nearer to the shiny picture of the game than to the normal one.
            let (_, new) = pictures(&files[SHINY_PICTURES]).unwrap();
            let (_, normal) = pictures(&before.pictures).unwrap();
            let (_, shiny) = pictures(&before.shiny).unwrap();
            let (new_materials, old_materials) = (material_pictures(&files[SHAPE]).unwrap(), material_pictures(&before.model).unwrap());
            let mut compared = 0;
            for picture in &new {
                let Some((material, _)) = new_materials.iter().find(|(_, used)| *used == picture.name) else { continue };
                let Some((_, name)) = old_materials.iter().find(|(other, _)| other == material) else { continue };
                let Some(old) = shiny.iter().find(|t| t.name == *name) else { continue };
                let plain = normal.iter().find(|t| t.name == *name).unwrap();
                if plain.rgba == old.rgba {
                    continue;
                }
                let near = |other: &Texture| {
                    let same = resized(other, picture.width, picture.height);
                    distance(&picture.rgba, &same).min(distance(&picture.rgba, &upside_down(&same, picture.width)))
                };
                assert!(near(old) < near(plain), "{species} {}: {} {}", picture.name, near(old), near(plain));
                compared += 1;
            }
            assert_eq!(compared, kept, "{species}");
            // A model with other materials keeps its own colors.
            let mut other = gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap();
            let stranger = game_colours(&archive, 150, 0).unwrap();
            assert_eq!(keep_shiny(&mut other, &stranger).unwrap(), 0, "{species}");
        }
    }

    /// With the dump of the game (`GEN6_DUMP`): the motion of a model that is exported, imported and read again moves like the original.
    #[test]
    fn an_exported_motion_moves_like_the_original_after_the_import() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let species: usize = std::env::var("GEN6_MOTION_SPECIES").ok().and_then(|s| s.parse().ok()).unwrap_or(25);
        let dump = Dump::open(&dump_root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let glb = crate::model_tab::glb_of_game_model(&archive, species).unwrap();
        let source = gen6_modelport::gltf::read_bytes(&glb, None).unwrap();
        let (templates, packs) = templates(&archive).unwrap();
        let files = VecFiles(gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap());
        let original_first = first_file(&archive, species as u32).unwrap();
        let original = crate::model_tab::battle_motions_for_test(&archive, original_first).unwrap();
        let converted = crate::model_tab::battle_motions_for_test(&files, 0).unwrap();
        let index = (0..original.len()).find(|&i| original.has(i) && converted.has(i)).unwrap();
        let (a, b) = (original.motion(index).unwrap(), converted.motion(index).unwrap());
        let frames = a.frames.min(b.frames) as usize;
        let mut worst_scale = 0.0f32;
        let mut worst_angle = 0.0f32;
        let mut worst_move = 0.0f32;
        let mut compared = 0;
        for frame in (0..frames).step_by(2) {
            let (pa, pb) = (a.pose(original.joints.len(), frame as f32), b.pose(converted.joints.len(), frame as f32));
            for (ja, joint) in original.joints.iter().enumerate().skip(1) {
                let Some(jb) = converted.joints.iter().position(|j| j.name == joint.name) else { continue };
                // A scale that the motion does not give is the scale 1.
                let (sa, sb) = (pa.joints[ja].scale.unwrap_or([1.0; 3]), pb.joints[jb].scale.unwrap_or([1.0; 3]));
                worst_scale = (0..3).fold(worst_scale, |worst, k| worst.max((sa[k] - sb[k]).abs()));
                let (Some(ra), Some(rb)) = (pa.joints[ja].rotation, pb.joints[jb].rotation) else { continue };
                // Two sets of angles can turn the same way: the matrices are compared.
                let (ma, mb) = (rotation_matrix(ra), rotation_matrix(rb));
                for r in 0..3 {
                    for c in 0..3 {
                        worst_angle = worst_angle.max((ma[r][c] - mb[r][c]).abs());
                    }
                }
                if let (Some(ta), Some(tb)) = (pa.joints[ja].translation, pb.joints[jb].translation) {
                    worst_move = worst_move.max((0..3).map(|k| (ta[k] - tb[k]).abs()).fold(0.0, f32::max));
                }
                compared += 1;
            }
        }
        eprintln!("compared {compared} joint poses: worst angle {worst_angle}, worst move {worst_move}");
        assert_eq!(a.frames, b.frames, "the motion keeps its number of frames");
        assert!(worst_scale < 0.02, "a scale is off by {worst_scale}");
        assert!(compared > 100);
        assert!(worst_angle < 0.06, "a rotation is off by {worst_angle}");
        assert!(worst_move < 0.6, "a translation is off by {worst_move}");
    }

    /// Debug helper: converts the .glb file `GEN6_GLB_IN` and draws the result with the viewer of the Model tab in `GEN6_GLB_RENDER`
    /// (a PNG file), and writes the pictures of the converted model next to it.
    #[test]
    fn a_converted_glb_file_is_drawn() {
        let (Ok(dump_root), Ok(input), Ok(output)) = (std::env::var("GEN6_DUMP"), std::env::var("GEN6_GLB_IN"), std::env::var("GEN6_GLB_RENDER")) else { return };
        let dump = Dump::open(&dump_root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let source = gen6_modelport::gltf::read(std::path::Path::new(&input)).unwrap();
        let (templates, packs) = templates(&archive).unwrap();
        let files = gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap();
        // The settings (pack 7): the height in centimetres and the collision box must be those of a Pokémon, not of a giant.
        // The points that the camera and the effects aim at (packs 5 and 6).
        for pack in [5, 6] {
            let motions = gen6_core::motion::MotionPack::parse(gen6_modelport::pc::entries(&files[pack]).unwrap()[0]).unwrap();
            assert!(motions.node("Center01").is_some() && motions.node("OverHead01").is_some(), "pack {pack} has no named point");
        }
        let setting = gen6_modelport::pc::entries(&files[7]).unwrap()[0].to_vec();
        let height = i32::from_le_bytes(setting[..4].try_into().unwrap());
        eprintln!("height {height} cm");
        assert!((10..1000).contains(&height), "the model is {height} cm tall");
        let files = VecFiles(files);
        let (model, textures) = crate::model_tab::read_model_for_test(&files, 0, false).unwrap();
        let by_name: std::collections::HashMap<_, _> = textures.iter().map(|t| (t.name.clone(), t.clone())).collect();
        for (k, yaw) in [(0, 0.5f32), (1, 2.6)] {
            let mut camera = gen6_core::render::Camera::default();
            camera.yaw = yaw;
            let pixels = gen6_core::render::render(&model, &by_name, &camera, 440, 440);
            let image = image::RgbaImage::from_raw(440, 440, pixels).unwrap();
            image.save(format!("{output}_{k}.png")).unwrap();
        }
        for t in &textures {
            let image = image::RgbaImage::from_raw(t.width as u32, t.height as u32, t.rgba.clone()).unwrap();
            image.save(format!("{output}_tex_{}.png", t.name)).unwrap();
        }
    }

    /// With the dump of the game (`GEN6_DUMP`): the relief of a model of the game goes to the glTF file as a normal map along the
    /// surface, and comes back in the game as a normal map in the space of the model that points the same way.
    #[test]
    fn the_relief_of_a_model_survives_the_export_and_the_import() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&dump_root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let (templates, packs) = templates(&archive).unwrap();
        let glb = crate::model_tab::glb_of_game_model(&archive, 25).unwrap();
        let source = gen6_modelport::gltf::read_bytes(&glb, None).unwrap();
        let with_relief: Vec<_> = source.materials.iter().filter(|m| m.normal_image.is_some()).collect();
        assert!(!with_relief.is_empty(), "the export has no normal map");
        let issues = gen6_modelport::relief::check(&source);
        assert!(issues.iter().all(|i| !i.is_error), "{issues:?}");
        let files = VecFiles(gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap());
        let (model, textures) = crate::model_tab::read_model_for_test(&files, 0, false).unwrap();
        let drawn: Vec<_> = model.materials.iter().filter(|m| m.gpu.as_ref().and_then(|g| g.lighting.as_ref()).map_or(false, |l| l.normal_map.is_some())).collect();
        assert!(!drawn.is_empty(), "no material of the imported model reads a normal map");
        for material in drawn {
            let unit = material.gpu.as_ref().unwrap().lighting.as_ref().unwrap().normal_map.unwrap();
            let picture = textures.iter().find(|t| t.name == material.units[unit].texture).expect("the normal map is in the model");
            // The picture of the game holds the direction at half its length: about the middle of the cube of colors, in the mean.
            let mean: f64 = picture.rgba.chunks_exact(4).map(|p| (f64::from(p[0]) + f64::from(p[1])) / 510.0).sum::<f64>() / (picture.rgba.len() / 4) as f64;
            assert!((0.35..0.65).contains(&mean), "{}: the mean of red and green is {mean}", picture.name);
        }

        // The direction of the relief at the same point of the surface, before and after: the vertices that stay at the same place
        // give the same direction when the normal map is read at their texture position.
        let (original, original_textures) = crate::model_tab::read_model_for_test(&archive, first_file(&archive, 25).unwrap(), false).unwrap();
        let read = |model: &gen6_core::model::Model, textures: &[gen6_core::model::Texture], mesh: &gen6_core::model::Mesh, v: &gen6_core::model::Vertex| -> Option<[f64; 3]> {
            let material = &model.materials[mesh.material];
            let unit = material.gpu.as_ref()?.lighting.as_ref()?.normal_map?;
            let placed = &material.units[unit];
            let picture = textures.iter().find(|t| t.name == placed.texture)?;
            let fold = |c: f64, n: usize, wrap: u8| -> usize {
                let i = (c * n as f64).floor() as i64;
                let n = n as i64;
                (match wrap {
                    3 => {
                        let m = i.rem_euclid(2 * n);
                        if m >= n { 2 * n - 1 - m } else { m }
                    }
                    2 => i.rem_euclid(n),
                    _ => i.clamp(0, n - 1),
                }) as usize
            };
            let x = fold(f64::from(placed.scale[0] * (v.uv[0] - placed.translation[0])), picture.width, placed.wrap[0]);
            let y = fold(f64::from(placed.scale[1] * (v.uv[1] - placed.translation[1])), picture.height, placed.wrap[1]);
            let p = &picture.rgba[(y * picture.width + x) * 4..];
            let d = [0, 1, 2].map(|k| f64::from(p[k]) / 255.0 * 2.0 - 1.0);
            let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            (length > 0.05).then(|| d.map(|c| c / length))
        };
        let key = |v: &gen6_core::model::Vertex| v.position.map(|c| (c * 20.0).round() as i32);
        let mut before: std::collections::HashMap<[i32; 3], [f64; 3]> = std::collections::HashMap::new();
        for mesh in &original.meshes {
            for v in &mesh.vertices {
                if let Some(d) = read(&original, &original_textures, mesh, v) {
                    before.insert(key(v), d);
                }
            }
        }
        let (mut compared, mut agree) = (0usize, 0.0f64);
        for mesh in &model.meshes {
            for v in &mesh.vertices {
                if let (Some(a), Some(b)) = (before.get(&key(v)), read(&model, &textures, mesh, v)) {
                    compared += 1;
                    agree += (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).max(-1.0);
                }
            }
        }
        assert!(compared > 100, "only {compared} vertices could be compared");
        assert!(agree / compared as f64 > 0.85, "the relief points the other way: mean cosine {} over {compared} vertices", agree / compared as f64);
    }

    /// With the dump of the game (`GEN6_DUMP`): small models (Joltik, Diglett, Flabébé) that are exported and imported again
    /// keep their size, as a big one does (Charizard).
    #[test]
    fn an_exported_model_keeps_its_size_after_the_import() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&dump_root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let (templates, packs) = templates(&archive).unwrap();
        let height = |model: &gen6_core::model::Model| {
            let heights = || model.meshes.iter().flat_map(|m| &m.vertices).map(|v| v.position[1]);
            heights().fold(f32::MIN, f32::max) - heights().fold(f32::MAX, f32::min)
        };
        for species in [595usize, 50, 669, 6] {
            let glb = crate::model_tab::glb_of_game_model(&archive, species).unwrap();
            let source = gen6_modelport::gltf::read_bytes(&glb, None).unwrap();
            let files = VecFiles(gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap());
            let first = first_file(&archive, species as u32).unwrap();
            let (original, _) = crate::model_tab::read_model_for_test(&archive, first, false).unwrap();
            let (imported, _) = crate::model_tab::read_model_for_test(&files, 0, false).unwrap();
            let ratio = height(&imported) / height(&original);
            assert!((0.98..1.02).contains(&ratio), "species {species}: the imported model is {ratio} times the original");
        }
    }

    /// With the dump of the game (`GEN6_DUMP`): the exported .glb file of a model of the game, with its motions, is imported again and the
    /// motions of the new model move.
    #[test]
    fn the_motions_of_an_exported_model_come_back_in_the_import() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&dump_root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let glb = crate::model_tab::glb_of_game_model(&archive, std::env::var("GEN6_GLB_SPECIES").ok().and_then(|s| s.parse().ok()).unwrap_or(25)).unwrap();
        if let Ok(path) = std::env::var("GEN6_GLB_OUT") {
            std::fs::write(path, &glb).unwrap();
        }
        let source = gen6_modelport::gltf::read_bytes(&glb, None).unwrap();
        assert!(source.animations.len() > 10, "the export has the motions: {}", source.animations.len());
        let (templates, packs) = templates(&archive).unwrap();
        let files = gen6_modelport::files::model_files(&source, &templates, &packs, "pm0724_00", 1.0).unwrap();
        // The battle pack: the first entry has the motions; the idle (slot 1) is not the rest pose of one frame.
        let battle = gen6_modelport::pc::entries(&files[5]).unwrap()[0].to_vec();
        let count = u32::from_le_bytes(battle[..4].try_into().unwrap()) as usize;
        let starts: Vec<usize> = (0..=count).map(|i| u32::from_le_bytes(battle[4 + 4 * i..8 + 4 * i].try_into().unwrap()) as usize).collect();
        // The size of each motion: up to the next one that exists.
        let sizes: Vec<usize> = (1..count).filter(|&k| starts[k] != 0).map(|k| starts[k + 1..].iter().find(|&&n| n != 0).map_or(0, |n| n - starts[k])).collect();
        let moving = sizes.iter().filter(|&&size| size > 200);
        // Studio's own reader reads the motions back, with the frames of the original.
        let pack = gen6_core::motion::MotionPack::parse(&battle).unwrap();
        let first = (0..pack.len()).find(|&i| pack.has(i)).unwrap();
        let motion = pack.motion(first).unwrap();
        assert!(motion.frames > 1, "a motion of {} frames", motion.frames);
        assert!(moving.count() >= 8, "most battle motions move");
    }

    /// With the dump of the game (`GEN6_DUMP`): a model made from a glTF file is read by the model tab like the models of the game.
    #[test]
    fn an_imported_model_is_read_back_like_a_model_of_the_game() {
        let Ok(dump_root) = std::env::var("GEN6_DUMP") else { return };
        let outer = std::env::temp_dir().join(format!("gen6_import_{}", std::process::id()));
        let sdmc = outer.join("sdmc");
        std::fs::create_dir_all(sdmc.join("gen6-studio")).unwrap();
        let sd = SdCard::open(sdmc.to_str().unwrap()).unwrap();
        let species = PackSpecies { name: "Alpha".into(), model: ModelRef::File { file: "Alpha".into() }, data: pack::to_hex(&[7u8; pack::DATA_SIZE]), moves: Vec::new(), evolutions: Vec::new() };
        let pack = Pack { id: "modeled".into(), name: "modeled".into(), version: "1".into(), species: vec![species], ..Pack::default() };
        let file = sdmc.join("modeled.gen6pack");
        pack.save_with_models(&file, &mut |_| Ok((0..8u8).map(|n| vec![n; 16]).collect())).unwrap();
        let mut library = Library::default();
        library.install(Pack::open(&file).unwrap()).unwrap();
        let dump = Dump::open(&dump_root).unwrap();
        library.apply(&sd, &dump).unwrap();

        let glb = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("modelport").join("tests").join("golden").join("model").join("body.gltf");
        let request = Request::Import { file: glb, species: Ref::key("Alpha"), form: 0, model_name: "pm0724_00".into(), scale: 1.0 };
        let message = run(sdmc.join("gen6-studio").to_str().unwrap(), &dump_root, &request).unwrap();
        assert!(message.starts_with("Imported"), "{message}");

        let models = crate::model_tab::SdModels::open(&sd.models_folder()).unwrap();
        let carrier = crate::model_tab::variants_of_sd(&models, 494);
        // The model of the pack that was replaced keeps its slot (the second one); the imported model has the next one.
        let own = carrier.first().expect("the carrier has its own model");
        let (model, textures) = crate::model_tab::read_model_for_test(&models, own.file + 16, false).unwrap();
        assert_eq!(model.bones.len(), 4, "the skeleton of the glTF file and the root of the game");
        assert!(!textures.is_empty());
        assert!(model.meshes.iter().map(|m| m.triangles.len()).sum::<usize>() >= 24, "the two boxes");

        // The numbers of the imported model (its hitbox) can be changed.
        let numbers_of = || {
            let models = crate::model_tab::SdModels::open(&sd.models_folder()).unwrap();
            let own = crate::model_tab::variants_of_sd(&models, 494)[0].file + 16;
            let file = crate::model_tab::Files::get(&models, own + gen6_core::model_settings::FILE_OFFSET).unwrap().into_owned();
            gen6_core::model_settings::ModelNumbers::parse(gen6_modelport::pc::entries(&file).unwrap()[0]).unwrap()
        };
        let mut numbers = numbers_of();
        numbers.box_max[1] += 25.0;
        let change = gen6_pack::library::ModelEdit { species: 724, slot: 0, numbers: Some(numbers), colors: None, base_colors: None, shadow: None };
        let owner = Owner::Pack { species: Ref::key("Alpha"), form: 0, model_name: "pm0724_00".into() };
        run(sdmc.join("gen6-studio").to_str().unwrap(), &dump_root, &Request::PackSettings { owner, edit: change }).unwrap();
        assert_eq!(numbers_of(), numbers);

        // The model of a species of the game: Venusaur (3), normal model.
        let glb = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("modelport").join("tests").join("golden").join("model").join("body.gltf");
        let sd_root = sdmc.join("gen6-studio");
        let request = Request::ImportGame { file: glb, species: 3, slot: 0, model_name: "pm0003_80".into(), scale: 1.0 };
        run(sd_root.to_str().unwrap(), &dump_root, &request).unwrap();
        // The index of the files has one entry for each file: a replaced file must not be there two times.
        let index = std::fs::read(sd.models_folder().join("index.bin")).unwrap();
        let count = u32::from_le_bytes(index[..4].try_into().unwrap()) as usize;
        let ids: Vec<u32> = (0..count).map(|i| u32::from_le_bytes(index[4 + 8 * i..8 + 8 * i].try_into().unwrap())).collect();
        let mut unique = ids.clone();
        unique.dedup();
        assert_eq!(ids, unique, "the index lists a file two times");
        let models = crate::model_tab::SdModels::open(&sd.models_folder()).unwrap();
        let venusaur = crate::model_tab::variants_of_sd(&models, 3);
        // The files of the models of the game that Studio copies are not compressed: the plugin compresses them for the game.
        for slot in &venusaur[1..3] {
            let first = crate::model_tab::Files::get(&models, slot.file).unwrap();
            assert!(!gen6_core::lz::is_compressed(&first), "the copy of a model of the game is still compressed");
        }
        assert!(venusaur.len() >= 2, "the species keeps all its models");
        let (replaced, _) = crate::model_tab::read_model_for_test(&models, venusaur[0].file, false).unwrap();
        assert_eq!(replaced.bones.len(), 4, "the normal model is the imported one");
        let (other, _) = crate::model_tab::read_model_for_test(&models, venusaur[1].file, false).unwrap();
        assert!(other.bones.len() > 4, "the other models are the ones of the game");
        run(sd_root.to_str().unwrap(), &dump_root, &Request::ResetGame { species: 3, slot: 0 }).unwrap();
        // A second return is not an error: it writes the files again, so no old model stays on the SD card.
        run(sd_root.to_str().unwrap(), &dump_root, &Request::ResetGame { species: 3, slot: 0 }).unwrap();

        // The reset gives back the model of the pack.
        let back = run(sdmc.join("gen6-studio").to_str().unwrap(), &dump_root, &Request::Reset { species: Ref::key("Alpha"), form: 0 }).unwrap();
        assert!(back.contains("back"), "{back}");
        let _ = std::fs::remove_dir_all(&outer);
    }
}
