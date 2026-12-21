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

//! The map as a .glb file (the binary form of glTF), for a 3D program: the ground, the objects of the blocks and the build models
//! that the blocks place, each one as an object of its own, with its pictures. A tile is 18 units long, as in the game.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};

use crate::bch::Texture;

/// The triangles of an object that use one picture.
pub struct Part {
    /// The name of the picture. A picture that is not in the list of the pictures gives the part its `color`.
    pub picture: String,
    /// The color of a part without a picture.
    pub colour: [u8; 4],
    pub positions: Vec<[f32; 3]>,
    /// The places in the picture, from its top left corner.
    pub uvs: Vec<[f32; 2]>,
    /// The color of each vertex: it darkens the picture (the shadows of the game).
    pub colours: Vec<[u8; 4]>,
    pub indices: Vec<u32>,
}

/// An object of the file: a 3D program shows it by its name.
pub struct Object {
    pub name: String,
    pub parts: Vec<Part>,
}

/// The numbers of glTF for the kinds of the values and of the buffers.
const FLOAT: u32 = 5126;
const BYTE: u32 = 5121;
const INDEX: u32 = 5125;
const VERTICES: u32 = 34962;
const ELEMENTS: u32 = 34963;
const REPEAT: u32 = 10497;
const LINEAR: u32 = 9729;
/// The marks of the two blocks of a .glb file.
const JSON_BLOCK: u32 = 0x4E4F534A;
const BINARY_BLOCK: u32 = 0x004E4942;

/// The data of the file, with the list of its views and of its values.
#[derive(Default)]
struct Buffer {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    /// Adds bytes at a place that is a multiple of 4. Gives the number of the view.
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let mut view = json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len() });
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.data.extend_from_slice(bytes);
        self.views.push(view);
        self.views.len() - 1
    }

    /// Adds a list of values. Gives its number.
    fn values(&mut self, bytes: &[u8], target: u32, kind: u32, count: usize, shape: &str) -> usize {
        let view = self.view(bytes, Some(target));
        self.accessors.push(json!({ "bufferView": view, "componentType": kind, "count": count, "type": shape }));
        self.accessors.len() - 1
    }
}

fn floats<const N: usize>(values: &[[f32; N]]) -> Vec<u8> {
    values.iter().flatten().flat_map(|value| value.to_le_bytes()).collect()
}

fn png_of(texture: &Texture) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, texture.width as u32, texture.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| format!("{}: {e}", texture.name))?;
        writer.write_image_data(&texture.rgba).map_err(|e| format!("{}: {e}", texture.name))?;
    }
    Ok(bytes)
}

/// The bytes of the .glb file of some objects. `textures` are the pictures by the name that the parts give. A part with nothing to
/// draw, and an object without such a part, are left out.
pub fn glb(objects: &[Object], textures: &HashMap<String, Texture>) -> Result<Vec<u8>, String> {
    let mut buffer = Buffer::default();
    let (mut nodes, mut meshes, mut materials, mut images, mut pictures) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // The material of each picture (or of each plain color).
    let mut made: BTreeMap<(String, [u8; 4]), usize> = BTreeMap::new();
    for object in objects {
        let mut primitives = Vec::new();
        for part in &object.parts {
            let count = part.positions.len();
            if count == 0 || part.indices.is_empty() {
                continue;
            }
            if part.uvs.len() != count || part.colours.len() != count || part.indices.iter().any(|&i| i as usize >= count) {
                return Err(format!("{}: a mesh does not hold together.", object.name));
            }
            let texture = textures.get(&part.picture).filter(|t| t.width > 0 && t.rgba.len() == t.width * t.height * 4);
            let key = match texture {
                Some(_) => (part.picture.clone(), [255; 4]),
                None => (String::new(), part.colour),
            };
            let material = match made.get(&key) {
                Some(&number) => number,
                None => {
                    let mut shine = json!({ "metallicFactor": 0.0, "roughnessFactor": 1.0 });
                    let mut material = json!({ "name": if key.0.is_empty() { "plain".to_string() } else { key.0.clone() }, "doubleSided": true });
                    match texture {
                        Some(texture) => {
                            let view = buffer.view(&png_of(texture)?, None);
                            images.push(json!({ "bufferView": view, "mimeType": "image/png", "name": part.picture }));
                            pictures.push(json!({ "source": images.len() - 1, "sampler": 0 }));
                            shine["baseColorTexture"] = json!({ "index": pictures.len() - 1 });
                            // The game does not draw the pixels that are more than half transparent.
                            if texture.rgba.chunks_exact(4).any(|pixel| pixel[3] < 128) {
                                material["alphaMode"] = json!("MASK");
                                material["alphaCutoff"] = json!(0.5);
                            }
                        }
                        None => shine["baseColorFactor"] = json!(part.colour.map(|v| f32::from(v) / 255.0)),
                    }
                    material["pbrMetallicRoughness"] = shine;
                    materials.push(material);
                    made.insert(key, materials.len() - 1);
                    materials.len() - 1
                }
            };
            let positions = buffer.values(&floats(&part.positions), VERTICES, FLOAT, count, "VEC3");
            // The box of the positions is asked for.
            let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
            for position in &part.positions {
                for axis in 0..3 {
                    low[axis] = low[axis].min(position[axis]);
                    high[axis] = high[axis].max(position[axis]);
                }
            }
            buffer.accessors[positions]["min"] = json!(low);
            buffer.accessors[positions]["max"] = json!(high);
            let uvs = buffer.values(&floats(&part.uvs), VERTICES, FLOAT, count, "VEC2");
            let colours: Vec<u8> = part.colours.iter().flatten().copied().collect();
            let colours = buffer.values(&colours, VERTICES, BYTE, count, "VEC4");
            buffer.accessors[colours]["normalized"] = json!(true);
            let indices: Vec<u8> = part.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
            let indices = buffer.values(&indices, ELEMENTS, INDEX, part.indices.len(), "SCALAR");
            primitives.push(json!({ "attributes": { "POSITION": positions, "TEXCOORD_0": uvs, "COLOR_0": colours }, "indices": indices, "material": material }));
        }
        if primitives.is_empty() {
            continue;
        }
        meshes.push(json!({ "name": object.name, "primitives": primitives }));
        nodes.push(json!({ "name": object.name, "mesh": meshes.len() - 1 }));
    }
    if nodes.is_empty() {
        return Err("There is nothing to write.".into());
    }
    while buffer.data.len() % 4 != 0 {
        buffer.data.push(0);
    }
    let mut file = json!({
        "asset": { "version": "2.0", "generator": "Gen6 Studio" },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<usize>>() }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": buffer.accessors,
        "bufferViews": buffer.views,
        "buffers": [{ "byteLength": buffer.data.len() }],
    });
    // A list that is empty is not allowed.
    if !images.is_empty() {
        file["images"] = json!(images);
        file["textures"] = json!(pictures);
        file["samplers"] = json!([{ "wrapS": REPEAT, "wrapT": REPEAT, "magFilter": LINEAR, "minFilter": LINEAR }]);
    }
    let mut text = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + buffer.data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    for word in [2, total as u32, text.len() as u32, JSON_BLOCK] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(&text);
    for word in [buffer.data.len() as u32, BINARY_BLOCK] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(&buffer.data);
    Ok(out)
}

#[cfg(test)]
mod test {
    use super::*;

    fn triangle(picture: &str) -> Part {
        Part { picture: picture.into(), colour: [10, 20, 30, 255], positions: vec![[0.0, 0.0, 0.0], [18.0, 0.0, 0.0], [0.0, 0.0, 18.0]], uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], colours: vec![[255; 4]; 3], indices: vec![0, 1, 2] }
    }

    #[test]
    fn the_objects_are_in_the_file_with_their_pictures() {
        let textures = HashMap::from([("grass".to_string(), Texture { name: "grass".into(), width: 2, height: 2, rgba: [0, 200, 0, 255].repeat(4) })]);
        let objects = [
            Object { name: "ground".into(), parts: vec![triangle("grass")] },
            Object { name: "tree".into(), parts: vec![triangle("grass"), triangle("not there")] },
            Object { name: "empty".into(), parts: vec![] },
        ];
        let file = glb(&objects, &textures).unwrap();
        assert_eq!(&file[..4], b"glTF");
        assert_eq!(u32::from_le_bytes(file[8..12].try_into().unwrap()) as usize, file.len());
        let length = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
        assert_eq!(length % 4, 0);
        let head: Value = serde_json::from_slice(&file[20..20 + length]).unwrap();
        let names: Vec<&str> = head["nodes"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["ground", "tree"]);
        // One picture, shared; and a plain color for the part without a picture.
        assert_eq!((head["images"].as_array().unwrap().len(), head["materials"].as_array().unwrap().len()), (1, 2));
        assert_eq!(head["accessors"][0]["max"], json!([18.0, 0.0, 18.0]));
        let binary = u32::from_le_bytes(file[20 + length..24 + length].try_into().unwrap()) as usize;
        assert_eq!(head["buffers"][0]["byteLength"].as_u64().unwrap() as usize, binary);
        // A mesh that points outside its vertices is refused, and so is a file with nothing.
        let mut broken = triangle("grass");
        broken.indices = vec![0, 1, 9];
        assert!(glb(&[Object { name: "broken".into(), parts: vec![broken] }], &textures).is_err());
        assert!(glb(&[], &textures).is_err());
    }
}
