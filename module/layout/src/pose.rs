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

//! The look of a layout at one frame of an animation: the values of the animation are written in a copy of the layout, and the page
//! draws the copy.

use crate::bclan::Bclan;
use crate::bclyt::Bclyt;

/// Writes in `layout` what `anim` gives at `frame`: the position, the rotation, the scale and the size of the panes, their visibility,
/// the colors of their corners and their opacity, the colors of the materials, the matrix of the image and the image that is shown.
pub fn apply(layout: &mut Bclyt, anim: &Bclan, frame: f32) {
    let panes: Vec<(String, usize)> = layout.nodes().iter().map(|n| (layout.name(n.block), n.block)).collect();
    let images = layout.textures();
    let animation_images = anim.image_names();
    for track in &anim.tracks {
        // A track is a pane or a material, by its name.
        let pane = (track.kind == 0).then(|| panes.iter().find(|(name, _)| *name == track.name).map(|(_, b)| *b)).flatten();
        let material = (track.kind != 0).then(|| layout.material_by_name(&track.name)).flatten();
        if pane.is_none() && material.is_none() {
            continue;
        }
        for channel in &track.channels {
            let Some(value) = anim.sample(channel, frame) else {
                continue;
            };
            let component = channel.component as usize;
            match (&channel.kind, pane, material) {
                (b"CLPA", Some(b), _) => {
                    let (mut p, mut r, mut s, mut z) = (layout.position(b), layout.rotation(b), layout.scale(b), layout.size(b));
                    match component {
                        0..=2 => p[component] = value,
                        3..=5 => r[component - 3] = value,
                        6 | 7 => s[component - 6] = value,
                        8 | 9 => z[component - 8] = value,
                        _ => {}
                    }
                    layout.set_position(b, p);
                    layout.set_rotation(b, r);
                    layout.set_scale(b, s);
                    layout.set_size(b, z);
                }
                (b"CLVI", Some(b), _) => layout.set_visible(b, value >= 0.5),
                (b"CLVC", Some(b), _) => {
                    let byte = value.round().clamp(0.0, 255.0) as u8;
                    if component == 16 {
                        layout.set_alpha(b, byte);
                    } else if component < 16 {
                        let mut colors = layout.corner_colors(b);
                        colors[component / 4][component % 4] = byte;
                        layout.set_corner_colors(b, colors);
                        let mut window = layout.window_colors(b);
                        window[component / 4][component % 4] = byte;
                        layout.set_window_colors(b, window);
                    }
                }
                (b"CLMC", _, Some(m)) => {
                    let (slot, part) = (component / 4, component % 4);
                    if slot < 7 {
                        let mut color = layout.material_colors(m)[slot];
                        color[part] = value.round().clamp(0.0, 255.0) as u8;
                        layout.set_material_color(m, slot, color);
                    }
                }
                (b"CLTS", _, Some(m)) => {
                    if component < 5 {
                        let mut srt = layout.materials().get(m).and_then(|x| x.srt).unwrap_or([0.0, 0.0, 0.0, 1.0, 1.0]);
                        srt[component] = value;
                        layout.set_material_srt(m, srt);
                    }
                }
                (b"CLTP", _, Some(m)) => {
                    if component == 0 {
                        let name = animation_images.get(value.round().max(0.0) as usize);
                        if let Some(index) = name.and_then(|n| images.iter().position(|i| i == n)) {
                            layout.set_material_texture(m, index);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::Bundle;
    use gen6_core::{Dump, Garc};

    /// The animation of the Bag changes the white of a material: at its frame the material has the color of the animation.
    #[test]
    fn the_bag_animation_changes_the_white_of_the_material() {
        let Ok(path) = std::env::var("GEN6_DUMP") else {
            return;
        };
        let dump = Dump::open(&path).unwrap();
        // The Bag of X and Y is another screen, without these animations.
        if dump.game().is_x_y() {
            return;
        }
        let garc = Garc::open(&dump.archive(61)).unwrap();
        let bundle = Bundle::parse(garc.file(0, 0).unwrap()).unwrap();
        let mut layout = Bclyt::parse(&bundle.darc.find("bag_upper.bclyt").unwrap().data).unwrap();
        let mut seen = Vec::new();
        for name in ["ball", "defa", "kaifuku", "kinomi", "sort", "taisetu", "waza"] {
            let anim = Bclan::parse(&bundle.darc.find(&format!("bag_upper_category_bg_{name}.bclan")).unwrap().data).unwrap();
            let mut copy = layout.clone();
            apply(&mut copy, &anim, 0.0);
            let white = copy.material_colors(copy.material_by_name("as").unwrap())[1];
            assert_eq!(copy.blocks.len(), layout.blocks.len());
            if !seen.contains(&white) {
                seen.push(white);
            }
        }
        assert!(seen.len() >= 5, "each category has its own color: {seen:?}");
        layout.set_material_color(layout.material_by_name("as").unwrap(), 1, [1, 2, 3, 4]);
        assert_eq!(layout.material_colors(layout.material_by_name("as").unwrap())[1], [1, 2, 3, 4]);
    }

    /// The image names of the animations are read, and a smooth key goes from one value to the next.
    #[test]
    fn the_names_of_the_images_and_the_curves_are_read() {
        let Ok(path) = std::env::var("GEN6_DUMP") else {
            return;
        };
        let dump = Dump::open(&path).unwrap();
        let mut found = false;
        'all: for number in 0..300 {
            let p = dump.archive(number);
            if !p.is_file() || std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0) > 60_000_000 {
                continue;
            }
            let Ok(garc) = Garc::open(&p) else { continue };
            for id in 0..garc.file_count() {
                let Some(file) = garc.file(id, 0) else {
                    continue;
                };
                let Ok(bundle) = Bundle::parse(file) else {
                    continue;
                };
                for f in bundle.darc.files.iter().filter(|f| f.path.ends_with(".bclan")) {
                    let a = Bclan::parse(&f.data).unwrap();
                    for t in &a.tracks {
                        for c in t.channels.iter().filter(|c| c.curve == 2 && c.keys.len() >= 2) {
                            let (first, last) = (a.frame(&c.keys[0]), a.frame(&c.keys[c.keys.len() - 1]));
                            if last > first {
                                let mid = a.sample(c, (first + last) / 2.0).unwrap();
                                assert!(mid.is_finite());
                                assert_eq!(a.sample(c, first - 1.0), a.sample(c, first));
                                assert_eq!(a.sample(c, last + 1.0), a.sample(c, last));
                                found = true;
                            }
                        }
                    }
                    if f.data.windows(4).any(|w| w == b"CLTP") {
                        assert!(!a.image_names().is_empty(), "{} has an image step with no name", f.path);
                    }
                    if found && a.image_names().len() > 0 {
                        break 'all;
                    }
                }
            }
        }
        assert!(found);
    }

    /// Each setter changes its own bytes and nothing else, and what it wrote is read again.
    #[test]
    fn the_setters_change_only_their_own_bytes() {
        let Ok(path) = std::env::var("GEN6_DUMP") else {
            return;
        };
        let dump = Dump::open(&path).unwrap();
        let garc = Garc::open(&dump.archive(61)).unwrap();
        let bundle = Bundle::parse(garc.file(0, 0).unwrap()).unwrap();
        let original = Bclyt::parse(&bundle.darc.find("bag_lower.bclyt").unwrap().data).unwrap();
        let differ = |a: &Bclyt, b: &Bclyt| -> Vec<usize> { (0..a.blocks.len()).filter(|&i| a.blocks[i] != b.blocks[i]).collect() };
        let nodes = original.nodes();
        let picture = nodes.iter().find(|n| n.kind == crate::bclyt::Kind::Picture && original.has_corner_uvs(n.block)).unwrap().block;
        let mut l = original.clone();
        l.set_corner_colors(picture, [[1, 2, 3, 4]; 4]);
        assert_eq!(differ(&original, &l), vec![picture]);
        assert_eq!(l.corner_colors(picture), [[1, 2, 3, 4]; 4]);
        let mut l = original.clone();
        l.set_corner_uvs(picture, [[0.25, 0.5]; 4]);
        assert_eq!(differ(&original, &l), vec![picture]);
        assert_eq!(l.corner_uvs(picture)[2], [0.25, 0.5]);
        let mat = original.material_index(picture).unwrap();
        let mut l = original.clone();
        l.set_material_color(mat, 1, [9, 8, 7, 6]);
        l.set_material_texture(mat, 0);
        l.set_material_wrap(mat, (1, 2));
        l.set_material_srt(mat, [0.5, 0.25, 90.0, 2.0, 3.0]);
        assert!(differ(&original, &l).iter().all(|&i| &l.blocks[i].tag == b"mat1"));
        assert_eq!(l.material_colors(mat)[1], [9, 8, 7, 6]);
        let info = l.materials()[mat];
        assert_eq!(info.texture, Some(0));
        assert_eq!(info.wrap, (1, 2));
        if let Some(srt) = info.srt {
            assert_eq!(srt, [0.5, 0.25, 90.0, 2.0, 3.0]);
        }
        // A text: a shorter text is written, and the first one written again gives the same bytes.
        let text = nodes.iter().find(|n| n.kind == crate::bclyt::Kind::Text && original.text_capacity(n.block) >= 4 && !original.text(n.block).is_empty()).unwrap().block;
        let first = original.text(text);
        let mut l = original.clone();
        assert!(l.set_text(text, "Ab"));
        assert_eq!(l.text(text), "Ab");
        assert_eq!(differ(&original, &l), vec![text]);
        assert!(l.set_text(text, &first));
        assert!(l == original, "the same text gives the same bytes");
        let long = "x".repeat(original.text_capacity(text) + 20);
        assert!(l.set_text(text, &long), "a longer text makes the block bigger");
        assert_eq!(l.text(text), long);
        let again = Bclyt::parse(&l.to_bytes()).unwrap();
        assert_eq!(again.to_bytes(), l.to_bytes(), "the file with the longer text is read again");
        assert_eq!(again.text(text), long);
        assert!(l.set_text(text, &first));
        assert_eq!(l.text(text), first, "and back (the room that the game keeps stays as large as it became)");
        assert!(!l.set_text(text, &"x".repeat(1001)), "a text that is too long is refused");
        l.set_text_colors(text, [[1, 2, 3, 4], [5, 6, 7, 8]]);
        assert_eq!(l.text_colors(text), [[1, 2, 3, 4], [5, 6, 7, 8]]);
        assert_eq!(l.font_size(text), original.font_size(text), "the colors do not touch the size");
        // The pane.
        l.set_influenced_alpha(text, !original.influenced_alpha(text));
        assert_ne!(l.influenced_alpha(text), original.influenced_alpha(text));
    }
}
