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

//! The touch zones of Pokémon-Amie: where the game finds which part of a Pokémon the stylus touches. Each model has, next
//! to each of its color pictures, a gray picture with the same name and "Id": the value of a pixel is the number of the
//! zone. The colors here are the ones of the view, not of the game. Left and right are the ones of the Pokémon.
//!
//! A zone picture covers the model as the texture positions of the mesh say: without the mirror of the color pictures, so
//! the two sides can differ. The pictures of the eyes and of the mouth have zones for their look at rest only.

use std::collections::{BTreeSet, HashMap};

use gen6_core::model::{Model, Texture};

/// The place of the file of the zone pictures among the files of a model.
pub const FILE_OFFSET: usize = 4;

/// The end of the name of a zone picture, after the name of the color picture.
pub const SUFFIX: &str = "Id";

pub struct Zone {
    pub name: &'static str,
    pub note: &'static str,
    pub color: [u8; 3],
}

/// The zones by their number.
pub const ZONES: &[Zone] = &[
    Zone { name: "No reaction", note: "Nothing happens here.", color: [0x20, 0x20, 0x20] },
    Zone { name: "Body", note: "The plain body: a usual pet.", color: [0xd0, 0xd0, 0xd0] },
    Zone { name: "Right ear", note: "The ear that bends under the stylus.", color: [0x3c, 0xb4, 0x4b] },
    Zone { name: "Left ear", note: "The ear that bends under the stylus.", color: [0xff, 0xe1, 0x19] },
    Zone { name: "Right eye, upper", note: "Petting an eye: the eyes close.", color: [0x00, 0x82, 0xc8] },
    Zone { name: "Right eye, lower", note: "Petting an eye: the eyes close.", color: [0x00, 0x4b, 0x73] },
    Zone { name: "Left eye, upper", note: "Petting an eye: the eyes close.", color: [0xf5, 0x82, 0x31] },
    Zone { name: "Left eye, lower", note: "Petting an eye: the eyes close.", color: [0x8c, 0x4a, 0x1c] },
    Zone { name: "Head, upper (face)", note: "The Pokémon lowers its head to the pet.", color: [0x91, 0x1e, 0xb4] },
    Zone { name: "Head, lower (chin)", note: "The Pokémon raises its head to the pet.", color: [0x46, 0xf0, 0xf0] },
    Zone { name: "Paw", note: "The hand: it allows the high five.", color: [0xf0, 0x32, 0xe6] },
    Zone { name: "Spiky, upper", note: "It pricks.", color: [0xaa, 0x00, 0x00] },
    Zone { name: "Spiky, lower", note: "It pricks.", color: [0x6e, 0x00, 0x00] },
    Zone { name: "Ghost, upper", note: "The stylus goes through a ghost.", color: [0xb4, 0xb4, 0xff] },
    Zone { name: "Ghost, lower", note: "The stylus goes through a ghost.", color: [0x78, 0x78, 0xff] },
    Zone { name: "Fire, upper", note: "It burns.", color: [0xff, 0x5a, 0x3c] },
    Zone { name: "Fire, lower", note: "It burns.", color: [0xc8, 0x1e, 0x00] },
    Zone { name: "Electric, upper", note: "It gives a shock (the cheeks of Pikachu).", color: [0xd2, 0xf5, 0x3c] },
    Zone { name: "Electric, lower", note: "It gives a shock.", color: [0x9d, 0xb5, 0x1e] },
    Zone { name: "Jelly, upper", note: "Soft and wobbly (Ditto).", color: [0x32, 0xc8, 0xff] },
    Zone { name: "Jelly, lower", note: "Soft and wobbly (Ditto).", color: [0x00, 0x78, 0xff] },
    Zone { name: "Sludge, upper", note: "Sticky sludge.", color: [0x6a, 0x2f, 0x9b] },
    Zone { name: "Sludge, lower", note: "Sticky sludge.", color: [0x3c, 0x00, 0x9b] },
    Zone { name: "Ice, upper", note: "It is freezing.", color: [0xbb, 0xff, 0xff] },
    Zone { name: "Ice, lower", note: "It is freezing.", color: [0x78, 0xd0, 0xe0] },
    Zone { name: "Disliked, upper", note: "A place that it does not like (from 1 heart of affection).", color: [0xfa, 0xbe, 0xd4] },
    Zone { name: "Disliked, lower", note: "A place that it does not like (from 1 heart of affection).", color: [0xc9, 0x7f, 0x99] },
    Zone { name: "Liked, upper", note: "A place that it likes (from 1 heart of affection).", color: [0x00, 0xa0, 0xa0] },
    Zone { name: "Liked, lower", note: "A place that it likes (from 1 heart of affection).", color: [0x00, 0x64, 0x64] },
    Zone { name: "Ghost, disliked, upper", note: "A ghost part that it does not like.", color: [0x9a, 0x8f, 0xc0] },
    Zone { name: "Ghost, disliked, lower", note: "A ghost part that it does not like.", color: [0x6c, 0x62, 0x8f] },
    Zone { name: "Ghost, liked, upper", note: "A ghost part that it likes.", color: [0x8f, 0xc0, 0xc0] },
    Zone { name: "Ghost, liked, lower", note: "A ghost part that it likes.", color: [0x5f, 0x90, 0x90] },
    Zone { name: "Jelly, disliked, upper", note: "A jelly part that it does not like.", color: [0x8f, 0xa8, 0xe0] },
    Zone { name: "Jelly, disliked, lower", note: "A jelly part that it does not like.", color: [0x5f, 0x74, 0xa8] },
    Zone { name: "Jelly, liked, upper", note: "A jelly part that it likes.", color: [0x60, 0xd8, 0xb0] },
    Zone { name: "Jelly, liked, lower", note: "A jelly part that it likes.", color: [0x35, 0xa0, 0x80] },
    Zone { name: "Sludge, disliked, upper", note: "A sludge part that it does not like.", color: [0xa0, 0x50, 0x80] },
    Zone { name: "Sludge, disliked, lower", note: "A sludge part that it does not like.", color: [0x70, 0x30, 0x50] },
    Zone { name: "Sludge, liked, upper", note: "A sludge part that it likes.", color: [0x70, 0x60, 0xa8] },
    Zone { name: "Sludge, liked, lower", note: "A sludge part that it likes.", color: [0x46, 0x3c, 0x70] },
];

/// The color of a part that has no zone picture.
const GREY: [u8; 4] = [128, 128, 128, 255];
/// The color of a value that is not the number of a zone.
const UNKNOWN: [u8; 3] = [255, 255, 255];

/// The pictures that show the zones of a model, under the names of its color pictures (see `gen6_core::render::render_flat`),
/// and the numbers of the zones that the model has. `zones` are the zone pictures by their name.
pub fn pictures(model: &Model, zones: &HashMap<String, Texture>) -> (HashMap<String, Texture>, BTreeSet<u8>) {
    let (mut shown, mut present) = (HashMap::new(), BTreeSet::new());
    for material in &model.materials {
        let name = &material.texture;
        // A part laid on another one (an iris, a flame): where it has no zone, the one under it shows.
        let laid = material.transparent || gen6_core::render::is_mixed(material);
        let Some(zone) = zones.get(&format!("{name}{SUFFIX}")) else {
            // A part with no zones is gray. A laid part with no zones would hide the body: it is left out.
            if !laid {
                shown.insert(name.clone(), Texture { name: name.clone(), width: 1, height: 1, rgba: GREY.to_vec() });
            }
            continue;
        };
        let mut rgba = Vec::with_capacity(zone.rgba.len());
        for pixel in zone.rgba.chunks_exact(4) {
            let value = pixel[0];
            present.insert(value);
            let color = ZONES.get(usize::from(value)).map_or(UNKNOWN, |zone| zone.color);
            rgba.extend([color[0], color[1], color[2], if laid && value == 0 { 0 } else { 255 }]);
        }
        shown.insert(name.clone(), Texture { name: name.clone(), width: zone.width, height: zone.height, rgba });
    }
    (shown, present)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gen6_core::model::Material;

    #[test]
    fn each_value_takes_the_color_of_its_zone() {
        let model = Model { materials: vec![Material { texture: "body".into(), ..Material::default() }, Material { texture: "none".into(), ..Material::default() }], ..Model::default() };
        let zone = Texture { name: "bodyId".into(), width: 2, height: 1, rgba: vec![1, 1, 1, 255, 17, 17, 17, 255] };
        let zones = HashMap::from([(zone.name.clone(), zone)]);
        let (shown, present) = pictures(&model, &zones);
        assert_eq!(present, BTreeSet::from([1, 17]));
        assert_eq!(shown["body"].rgba[4..7], ZONES[17].color);
        assert_eq!(shown["none"].rgba, GREY);
        assert_eq!(ZONES.len(), 41);
    }
}
