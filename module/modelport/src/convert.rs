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

//! The whole conversion: a glTF file and the templates of the game become the files of a Pokémon model.

use crate::geometry::{self, Prim};
use crate::gltf::Source;
use crate::model::{self, Cover, Finish, Layout, MaterialSpec, MeshSpec, ModelSpec, Unit};
use crate::relief;
use crate::skeleton;
use crate::template::Template;
use crate::texture::{self, Texture};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The units of a model in the file: a unit of the game is a meter for 100 units of the model.
pub const UNITS_PER_METER: f64 = 100.0;
/// A texture is at most 256 x 256 pixels.
const TEXTURE_PIXELS: usize = 256 * 256;

/// What the conversion needs from the game: the models that the materials are cloned from, the shadow model that gives the layout of the
/// shadow, and the motion packs whose slots the new ones follow.
pub struct Templates {
    /// The model of the species that lends its slot, then the models that widen the choice of materials.
    pub models: Vec<Template>,
    pub shadow: Template,
    /// The model that finds the touched place, for a model that goes to X and Y. Empty until [`Templates::with_touch`].
    pub touch: Vec<Template>,
    pub battle_motions: Vec<u8>,
    pub amie_motions: Vec<u8>,
}

/// The species whose models widen the choice of materials, after the species that lends its slot.
pub const POOL: [u32; 6] = [25, 494, 19, 51, 88, 26];

impl Templates {
    /// Takes the touch model of the species that lends its slot from its pack of touch zone files.
    pub fn with_touch(mut self, zones: &[u8]) -> Result<Templates, String> {
        let model = *crate::pc::entries(zones)?.get(1).ok_or("The pack of the touch zones has no model.")?;
        self.touch = vec![Template::open(model)?];
        Ok(self)
    }

    /// From the first pack of the model of the species that lends its slot, the first packs of the models of the pool, and the battle and
    /// Pokémon-Amie motion packs of the first species. A first pack holds the model and the shadow model.
    pub fn open(own: &[u8], pool: &[Vec<u8>], battle: &[u8], amie: &[u8]) -> Result<Templates, String> {
        let entries = crate::pc::entries(own)?;
        let [model, shadow] = [entries.first(), entries.get(1)].map(|e| e.ok_or("The pack of the model has no shadow model."));
        let mut models = vec![Template::open(model?)?];
        for pack in pool {
            models.push(Template::open(crate::pc::entries(pack)?.first().ok_or("A pack of the pool is empty.")?)?);
        }
        let first = |pack: &[u8]| -> Result<Vec<u8>, String> { Ok(crate::pc::entries(pack)?.first().ok_or("A motion pack is empty.")?.to_vec()) };
        Ok(Templates { models, shadow: Template::open(shadow?)?, touch: Vec::new(), battle_motions: first(battle)?, amie_motions: first(amie)? })
    }

    /// From the folder of extracted models of the tools of the repository (`pm0025_00_oras` and the like).
    pub fn from_tools(folder: &std::path::Path, species: u32) -> Result<Templates, String> {
        let read = |sp: u32, file: &str| std::fs::read(folder.join(format!("pm{sp:04}_00_oras")).join(file)).map_err(|e| format!("{file}: {e}"));
        let pool: Vec<Vec<u8>> = POOL.iter().map(|&sp| read(sp, "0_common.pc")).collect::<Result<_, _>>()?;
        Templates::open(&read(species, "0_common.pc")?, &pool, &read(species, "5_battle.pc")?, &read(species, "6_amie.pc")?)
    }
}

/// The files that come out of the conversion.
#[derive(Clone, Debug)]
pub struct Converted {
    pub model: Vec<u8>,
    pub shadow: Vec<u8>,
    pub textures: Vec<u8>,
    pub shiny_textures: Vec<u8>,
    pub battle_motions: Vec<u8>,
    pub amie_motions: Vec<u8>,
    pub material_names: Vec<String>,
    pub texture_names: Vec<String>,
}

/// A texture for the game from a picture: sides that are powers of two, at most 256 x 256 pixels (or `pixels`), RGBA8 for a picture with
/// transparency or RGB8, tiled.
pub fn make_texture(name: &str, rgba: &[u8], width: usize, height: usize, alpha: bool, pixels: Option<usize>) -> Texture {
    make_texture_with(name, rgba, width, height, alpha, pixels, false)
}

/// The same; with `compress` the picture is written in 16 bits for a pixel (RGB565, or RGBA4444 with transparency) as most pictures of the game are.
pub fn make_texture_with(name: &str, rgba: &[u8], width: usize, height: usize, alpha: bool, pixels: Option<usize>, compress: bool) -> Texture {
    let (mut w, mut h) = (width, height);
    let limit = pixels.unwrap_or(TEXTURE_PIXELS);
    while w * h > limit && w.min(h) > 8 {
        w = (w / 2).max(8);
        h = (h / 2).max(8);
    }
    // The tiles of the GPU are 8 x 8: a flat picture of 2 x 2 is stretched.
    w = w.max(8);
    h = h.max(8);
    let source: Vec<u8> = if (w, h) == (width, height) {
        rgba.to_vec()
    } else {
        let image = image::RgbaImage::from_raw(width as u32, height as u32, rgba.to_vec()).expect("a picture of the right size");
        image::imageops::resize(&image, w as u32, h as u32, image::imageops::FilterType::Lanczos3).into_raw()
    };
    if compress {
        let format = if alpha { 4 } else { 3 };
        // The encoder wants the first row at the bottom of the picture of the game.
        let flipped: Vec<u8> = source.chunks(w * 4).rev().flatten().copied().collect();
        if let Some(pixels) = gen6_core::model::encode_texture(format, w, h, &flipped) {
            return Texture { name: name.to_string(), width: w, height: h, format, mips: 1, pixels };
        }
    }
    let bpp = if alpha { 4 } else { 3 };
    // The pixels as the game reads them: ABGR (with alpha) or BGR, column by column ([x][y]), then tiled.
    let mut columns = Vec::with_capacity(w * h * bpp);
    for x in 0..w {
        for y in 0..h {
            let p = &source[(y * w + x) * 4..(y * w + x) * 4 + 4];
            if alpha {
                columns.extend_from_slice(&[p[3], p[2], p[1], p[0]]);
            } else {
                columns.extend_from_slice(&[p[2], p[1], p[0]]);
            }
        }
    }
    Texture { name: name.to_string(), width: w, height: h, format: if alpha { 0 } else { 1 }, mips: 1, pixels: texture::tile(&columns, h, w, bpp) }
}

fn material_layout(blend: bool, wrap: [u8; 2]) -> Layout {
    let unit = Unit { wrap: (wrap[0], wrap[1]), mag: 1, min: 3, lod: 0, border: None, mapping: 0 };
    Layout { units: BTreeMap::from([(0, unit)]), sources: [0.0; 4], priority: 0, layer: u32::from(blend) }
}

/// A motion pack from the animations of the file. The animations that Studio exports are named after the motion (`Battle · Idle A`) and go
/// to their slot; the animations of other files fill the battle slots with the one that looks like an idle. Without animation the model
/// keeps its rest pose in every motion.
fn motions(source: &Source, skeleton: &skeleton::Skeleton, scale: f64, battle: bool, template: &[u8]) -> Result<Vec<u8>, String> {
    use crate::animate::{animations, build_pack, motion_index, motion_name, Animation, Slots};
    let names: HashMap<usize, String> = skeleton.index.iter().map(|(&k, &place)| (k, skeleton.joints[place].name.clone())).collect();
    let all = animations(source, &names, scale);
    let own = |a: &Animation| a.name.starts_with("Battle · ") || a.name.starts_with("Pokémon-Amie · ");
    let wanted: Vec<Animation> = if battle {
        all.iter().filter(|a| !a.name.starts_with("Pokémon-Amie · ")).cloned().collect()
    } else {
        all.iter().filter(|a| a.name.starts_with("Pokémon-Amie · ")).cloned().collect()
    };
    let table: HashMap<usize, String> = wanted.iter().filter(|a| own(a)).filter_map(|a| Some((motion_index(battle, &a.name)?, a.name.clone()))).collect();
    let idle = motion_name(battle, 0);
    // Without Pokémon-Amie motions the first slot is still and so are the others.
    build_pack(template, &skeleton.joints, &wanted, &Slots { table: &table, idle: &idle, still_after_first: false })
}

/// Makes the files of a model from a glTF file.
///
/// `model_name` is the name of the model in the files (for example `pm0025_01`), `scale_factor` makes the model bigger or smaller.
pub fn convert(source: &Source, templates: &Templates, model_name: &str, scale_factor: f64) -> Result<Converted, String> {
    convert_with(source, templates, model_name, scale_factor, false)
}

/// The same, and `flip_pictures` turns the pictures upside down first: the texture coordinates of a glTF file start at the top of the picture,
/// those of the game at the bottom of the picture as the viewer of Studio shows it.
/// What the conversion makes before the model is written: the skeleton, the textures, the materials and the description of the meshes.
pub struct Prepared {
    pub scale: f64,
    pub skeleton: skeleton::Skeleton,
    pub textures: Vec<Texture>,
    /// The same textures with the colors of the shiny pictures of the file: the same names, sizes and formats.
    pub shiny_textures: Vec<Texture>,
    pub materials: Vec<MaterialSpec>,
    pub texture_names: HashMap<String, String>,
    pub spec: ModelSpec,
    pub aabb: ([f64; 3], [f64; 3]),
    all: Vec<(Prim, String, bool)>,
}

/// The skeleton, the textures, the materials and the meshes of a glTF file, for the game.
/// `keep_all_joints` keeps the joints that no vertex uses: the motions of a model move them by name.
pub fn prepare(source: &Source, model_name: &str, scale_factor: f64, flip_pictures: bool, keep_all_joints: bool, original: Option<&[skeleton::Joint]>) -> Result<Prepared, String> {
    prepare_with(source, model_name, scale_factor, flip_pictures, keep_all_joints, original, false)
}

/// The same; with `compress` the pictures are written in 16 bits for a pixel.
pub fn prepare_with(source: &Source, model_name: &str, scale_factor: f64, flip_pictures: bool, keep_all_joints: bool, original: Option<&[skeleton::Joint]>, compress: bool) -> Result<Prepared, String> {
    let scale = UNITS_PER_METER * scale_factor;
    // The joints that some vertex is weighted to.
    let mut used = BTreeSet::new();
    for primitive in &source.primitives {
        for (joints, weights) in primitive.joints.iter().zip(&primitive.weights) {
            for (&joint, &weight) in joints.iter().zip(weights) {
                if weight > 0.0 {
                    used.insert(joint as usize);
                }
            }
        }
    }
    if keep_all_joints {
        used.extend(0..source.joints.len());
    }
    let skeleton = match original {
        Some(joints) => skeleton::reuse(source, joints)?,
        None => skeleton::build(source, &used, scale as f32, model_name)?,
    };

    // The materials and the textures: one texture for each distinct picture (several materials may share one), because the game loads all
    // the textures of a model at once.
    struct Info {
        name: String,
        blend: bool,
        additive: bool,
        wrap: [u8; 2],
        image: (usize, usize, Vec<u8>),
        shiny: Vec<u8>,
        finish: Option<Finish>,
    }
    let mut infos = Vec::new();
    for material in &source.materials {
        let mut blend = material.blend;
        // Flames and glows are color on black: they add themselves to the scene. The files of Studio say how their materials
        // blend, so their names are not read.
        let lower = material.name.to_lowercase();
        let additive = !source.game_units && ["fire", "flame", "glow", "aura"].iter().any(|w| lower.contains(w));
        blend = blend || additive;
        let image = match material.image.and_then(|i| source.images.get(i)) {
            Some(image) => {
                // A picture with real transparency is blended whatever the material says.
                if image.rgba.chunks_exact(4).map(|p| p[3]).min().is_some_and(|alpha| alpha < 250) {
                    blend = true;
                }
                (image.width, image.height, image.rgba.clone())
            }
            None => {
                let c: Vec<u8> = material.base_color.iter().map(|v| (v * 255.0).round_ties_even() as u8).collect();
                (8, 8, c.iter().copied().cycle().take(8 * 8 * 4).collect())
            }
        };
        // The shiny colors, in the size and with the opacity of the normal picture: the two textures share their format.
        let shiny = match material.shiny_image.and_then(|i| source.images.get(i)).filter(|s| s.width > 0 && s.height > 0) {
            Some(other) => {
                let mut pixels = image.2.clone();
                for y in 0..image.1 {
                    for x in 0..image.0 {
                        let from = (y * other.height / image.1 * other.width + x * other.width / image.0) * 4;
                        pixels[(y * image.0 + x) * 4..][..3].copy_from_slice(&other.rgba[from..from + 3]);
                    }
                }
                pixels
            }
            None => image.2.clone(),
        };
        let turned = |pixels: Vec<u8>| -> Vec<u8> { if flip_pictures { pixels.chunks(image.0 * 4).rev().flatten().copied().collect() } else { pixels } };
        let shiny = turned(shiny);
        let image = (image.0, image.1, turned(image.2.clone()));
        // A file of Studio says how each material is drawn. A model that keeps the materials of the original model (a trainer)
        // keeps their way.
        let finish = (source.game_units && original.is_none()).then(|| {
            let cover = match (material.blend, material.mask) {
                (false, _) => Cover::Opaque,
                (true, true) => Cover::Cut,
                (true, false) => Cover::SeeThrough,
            };
            Finish { cover, unlit: material.unlit }
        });
        infos.push(Info { name: material.name.clone(), blend, additive, wrap: material.wrap, image, shiny, finish });
    }
    let mut textures: Vec<Texture> = Vec::new();
    let mut shiny_textures: Vec<Texture> = Vec::new();
    let mut groups: HashMap<(usize, usize, Vec<u8>, Vec<u8>, bool, bool), String> = HashMap::new();
    let mut materials: Vec<MaterialSpec> = Vec::new();
    for info in &infos {
        let key = (info.image.0, info.image.1, info.image.2.clone(), info.shiny.clone(), info.blend, info.additive);
        let texture_name = match groups.get(&key) {
            Some(found) => found.clone(),
            None => {
                let name = format!("{model_name}_{}", info.name);
                // An eye is a few pixels of the screen: 128 x 128 is plenty.
                let small = info.name.contains("eye").then_some(128 * 128);
                textures.push(make_texture_with(&name, &info.image.2, info.image.0, info.image.1, info.blend && !info.additive, small, compress));
                shiny_textures.push(make_texture_with(&name, &info.shiny, info.image.0, info.image.1, info.blend && !info.additive, small, compress));
                groups.insert(key, name.clone());
                name
            }
        };
        materials.push(MaterialSpec {
            names: Vec::new(),
            name: info.name.clone(),
            slots: [Some(format!("{texture_name}.tga")), None, None],
            uv: [Some([1.0, 1.0, 0.0, 0.0, 0.0]), None, None],
            blend: match info.finish {
                // The test of the opacity, and the mix.
                Some(finish) => vec![finish.cover != Cover::Opaque, finish.cover == Cover::SeeThrough, false],
                None => vec![info.blend, info.blend, info.additive],
            },
            layout: material_layout(info.finish.map_or(info.blend, |f| f.cover == Cover::SeeThrough), info.wrap),
            finish: info.finish,
            as_it_is: false,
            own: false,
        });
    }
    textures.push(make_texture_with("DummyTex", &[255; 32 * 32 * 4], 32, 32, true, None, compress));
    shiny_textures.push(make_texture_with("DummyTex", &[255; 32 * 32 * 4], 32, 32, true, None, compress));
    let texture_names: HashMap<String, String> = textures.iter().map(|t| (format!("{}.tga", t.name), t.name.clone())).collect();

    // The meshes.
    let reference_sign = 1.0;
    let mut meshes: Vec<MeshSpec> = Vec::new();
    let mut all: Vec<(Prim, String, bool)> = Vec::new();
    for (name, places) in &source.meshes {
        let (mut faces, mut datas) = (Vec::new(), Vec::new());
        for &place in places {
            let primitive = &source.primitives[place];
            let material = materials.get(primitive.material).ok_or("A mesh uses a material that is not in the file.")?;
            let data = geometry::read_primitive(primitive, &skeleton.index, scale);
            let flip = geometry::winding_sign(&data) != reference_sign;
            faces.extend(geometry::build_faces(&data, &material.name, flip));
            all.push((data.clone(), material.name.clone(), flip));
            datas.push(data);
        }
        let refs: Vec<&Prim> = datas.iter().collect();
        meshes.push(MeshSpec { name: name.clone(), aabb: geometry::bounds(&refs), faces });
    }
    // The normal maps: the game keeps the direction of the surface in the space of the model, the file gives it along the surface.
    // A model that keeps the materials of the original model (a trainer) has none of them.
    let mut texture_names = texture_names;
    if original.is_none() {
        for (place, material) in source.materials.iter().enumerate() {
            let Some(image) = material.normal_image.and_then(|i| source.images.get(i)) else { continue };
            let Some(spec) = materials.get_mut(place) else { continue };
            let prims: Vec<&Prim> = all.iter().filter(|(_, name, _)| *name == spec.name).map(|(p, _, _)| p).collect();
            if prims.is_empty() {
                continue;
            }
            let (moved, scale, translation) = relief::unfolded(&prims);
            let moved_refs: Vec<&Prim> = moved.iter().collect();
            let originals: Vec<&[[f64; 2]]> = prims.iter().map(|p| p.uv.as_slice()).collect();
            let (rgba, w, h, _) = relief::to_model_space(&moved_refs, &originals, material.wrap, &image.rgba, image.width, image.height, relief::output_size(image.width, image.height, scale));
            // The pictures are turned upside down like the colors, when the colors are.
            let rgba = if flip_pictures { rgba.chunks(w * 4).rev().flatten().copied().collect() } else { rgba };
            let name = format!("{model_name}_{}Nor", spec.name);
            // Not compressed: a normal map that loses bits turns the lighting into blocks.
            let at = textures.len() - 1;
            textures.insert(at, make_texture_with(&name, &rgba, w, h, false, None, false));
            shiny_textures.insert(at, make_texture_with(&name, &rgba, w, h, false, None, false));
            spec.slots[2] = Some(format!("{name}.tga"));
            spec.uv[2] = Some([scale[0], scale[1], 0.0, translation[0], translation[1]]);
        }
        texture_names = textures.iter().map(|t| (format!("{}.tga", t.name), t.name.clone())).collect();
    }
    let all_refs: Vec<&Prim> = all.iter().map(|(p, _, _)| p).collect();
    let aabb = geometry::bounds(&all_refs);
    let spec = ModelSpec { aabb, joints: skeleton.joints.clone(), materials: materials.clone(), meshes, tables: Vec::new() };
    Ok(Prepared { scale, skeleton, textures, shiny_textures, materials, texture_names, spec, aabb, all })
}

pub fn convert_with(source: &Source, templates: &Templates, model_name: &str, scale_factor: f64, flip_pictures: bool) -> Result<Converted, String> {
    let Prepared { scale, skeleton, textures, shiny_textures, materials, texture_names, spec, aabb, all } = prepare(source, model_name, scale_factor, flip_pictures, false, None)?;
    let model = model::write_model_file(&spec, &templates.models, model_name, &texture_names)?;

    // The shadow: the body, coarsened, on one material.
    let size = (0..3).map(|k| aabb.1[k] - aabb.0[k]).fold(f64::MIN, f64::max);
    // The materials that let what is behind them show cast no shadow.
    let blends: HashMap<&str, bool> = materials.iter().map(|m| (m.name.as_str(), m.finish.map_or(m.blend[0], |f| f.cover == Cover::SeeThrough))).collect();
    let mut shadow_faces = Vec::new();
    for (data, material, flip) in &all {
        if blends.get(material.as_str()).copied().unwrap_or(false) {
            continue;
        }
        let coarse = geometry::cluster(data, size / geometry::SHADOW_DIVISIONS);
        if !coarse.tris.is_empty() {
            shadow_faces.extend(geometry::build_faces(&coarse, "PressShadowMaterial_PressShadow", *flip));
        }
    }
    let shadow_material = MaterialSpec {
        names: Vec::new(),
        name: "PressShadowMaterial_PressShadow".into(),
        slots: [None, None, None],
        uv: [None, None, None],
        blend: vec![true, false],
        layout: Layout { units: BTreeMap::new(), sources: [0.0; 4], priority: 0, layer: 0 },
        finish: None,
        as_it_is: false,
            own: false,
    };
    let shadow_spec = ModelSpec { aabb, joints: skeleton.joints.clone(), materials: vec![shadow_material], meshes: vec![MeshSpec { name: "BodySkin".into(), aabb, faces: shadow_faces }], tables: Vec::new() };
    let shadow = model::write_model_file(&shadow_spec, std::slice::from_ref(&templates.shadow), &format!("{model_name}_shadow"), &texture_names)?;

    let old = templates.models.first().is_some_and(|t| t.old);
    let textures_file = texture::write_texture_bch(textures.clone(), old);
    Ok(Converted {
        model,
        shadow,
        shiny_textures: texture::write_texture_bch(shiny_textures, old),
        textures: textures_file,
        battle_motions: motions(source, &skeleton, scale, true, &templates.battle_motions)?,
        amie_motions: motions(source, &skeleton, scale, false, &templates.amie_motions)?,
        material_names: materials.iter().map(|m| m.name.clone()).collect(),
        texture_names: textures.iter().map(|t| t.name.clone()).collect(),
    })
}

#[cfg(test)]
mod test {
    use super::*;
    use std::path::Path;

    const TOOLS: &str = r"C:\Users\David\CLionProjects\ctrpluginframework\gen6-studio-plugin\private\tools";

    fn read(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn templates() -> Option<Templates> {
        let tools = Path::new(TOOLS);
        tools.exists().then(|| Templates::from_tools(tools, 25).unwrap())
    }

    fn first_difference(a: &[u8], b: &[u8]) -> String {
        match a.iter().zip(b).position(|(x, y)| x != y) {
            Some(at) => format!("first difference at {at:#x} ({:#x} against {:#x}), sizes {} and {}", a[at], b[at], a.len(), b.len()),
            None => format!("same start, sizes {} and {}", a.len(), b.len()),
        }
    }

    /// A material of a file of Studio is drawn as the file says, whatever the template: the steps and the mix are read back by
    /// the reader of Studio.
    #[test]
    fn the_materials_of_a_file_of_studio_are_drawn_as_it_says() {
        let Some(templates) = templates() else { return };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join("model");
        let mut source = crate::gltf::read(&dir.join("body.gltf")).unwrap();
        source.game_units = true;
        for (blend, mask, unlit) in [(false, false, false), (true, true, false), (true, false, false), (true, true, true)] {
            for material in &mut source.materials {
                (material.blend, material.mask, material.unlit) = (blend, mask, unlit);
            }
            let made = convert(&source, &templates, "pm0025_01", 0.01).unwrap();
            let model = gen6_core::model::parse_model(&made.model).unwrap();
            for material in &model.materials {
                let state = &material.state;
                let mixes = (state.color_source, state.color_destination) != (1, 0);
                assert_eq!((mixes, state.alpha_test.map(|t| t.1), state.depth_write), match (blend, mask) {
                    (false, _) => (false, None, true),
                    (true, true) => (false, Some(127), true),
                    (true, false) => (true, Some(0), false),
                }, "{}", material.name);
                // The color comes only from the first picture, the one that the source gives.
                let used = |stage: &gen6_core::model::Stage| {
                    let count = |mode: u8| match mode {
                        0 => 1,
                        4 | 8 | 9 => 3,
                        _ => 2,
                    };
                    stage.color_source[..count(stage.color_mode)].iter().any(|&s| s == 4 || s == 5)
                };
                assert!(!material.stages.iter().any(used), "{}: {:?}", material.name, material.stages);
                // In full light the steps give the color of the picture.
                let picture = gen6_core::model::Texture { name: String::new(), width: 1, height: 1, rgba: vec![200, 70, 40, 255] };
                let shown = gen6_core::render::combine(material, &[Some(&picture), None, None], [0.5; 2], 1.0, [1.0; 4]);
                let gap = (shown[0] - 200.0 / 255.0).abs().max((shown[1] - 70.0 / 255.0).abs()).max((shown[2] - 40.0 / 255.0).abs());
                assert!(gap < 0.3, "{}: the color is {shown:?}", material.name);
                if unlit {
                    assert_eq!((material.stages[0].color_source[0], material.stages[0].alpha_source[0], material.stages[1].color_source[0]), (3, 3, 15));
                } else if blend {
                    assert_eq!((material.stages[5].alpha_source[0], material.stages[5].alpha_mode), (3, 0));
                }
            }
        }
    }

    #[test]
    fn the_files_are_the_ones_of_the_python_tool() {
        let Some(templates) = templates() else { return };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join("model");
        let source = crate::gltf::read(&dir.join("body.gltf")).unwrap();
        let out = convert(&source, &templates, "pm0025_01", 1.0).unwrap();
        let work = dir.join("work").join("za_out_test");
        let mut wrong = Vec::new();
        for (name, bytes) in [("tex.bch", &out.textures), ("tex_rare.bch", &out.shiny_textures), ("battle.gmp", &out.battle_motions), ("amie.gmp", &out.amie_motions), ("shadow.bch", &out.shadow), ("model.bch", &out.model)] {
            let expected = read(&work.join(name));
            if &expected != bytes {
                wrong.push(format!("{name}: {}", first_difference(&expected, bytes)));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The animated model: the motions are read back by the reader of Studio, with the number of frames of the animation (1.6 seconds).
    #[test]
    fn the_battle_motions_of_an_animated_model_are_read_back() {
        let Some(templates) = templates() else { return };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join("model");
        let source = crate::gltf::read(&dir.join("anim.gltf")).unwrap();
        let out = convert(&source, &templates, "pm0025_01", 1.0).unwrap();
        let pack = gen6_core::motion::MotionPack::parse(&out.battle_motions).unwrap();
        let first = (0..pack.len()).find(|&i| pack.has(i)).expect("a motion");
        let motion = pack.motion(first).unwrap();
        assert_eq!(motion.frames, 48);
    }
}
