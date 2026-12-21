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

//! The Dynamax button on the lower screen of the move choice.
//!
//! [`move_choice_with_dynamax`] changes the layout of the move choice: the Mega Evolution button goes to the left, smaller, and a
//! copy of it with the Dynamax picture goes to the right of it. The plugin reads the touch on the Dynamax button itself, so the
//! constants of this file are also the touch area.

use crate::bclyt::Bclyt;
use crate::bundle::Bundle;
use crate::tex;
use gen6_core::{Dump, Garc, SdCard};

/// The size of the two buttons compared with the Mega Evolution button of the game.
pub const BUTTON_SCALE: f32 = 0.75;
/// The place of the middle of the Mega Evolution button, in pixels from the middle of the lower screen (to the right).
pub const MEGA_X: f32 = -85.0;
/// The place of the middle of the Dynamax button.
pub const DYNAMAX_X: f32 = 30.0;
/// The number of the pane of the Dynamax button (the first name that the move choice does not have in the game). The plugin uses it.
pub const FIRST_NEW_PANE: usize = 138;
/// The bottom of the screen: the buttons stand on it.
const BOTTOM: f32 = -120.0;

/// The name of the layout and of the picture that the new button uses.
pub const LAYOUT: &str = "waza_select.bclyt";
const NEW_IMAGE: &str = "dynamax_button.bclim";
/// The three skins of the button: ready, bright (the button blinks between the two, and shows the second when it is touched), and
/// off (used: no more animation). Each has its own pane, one after the other.
const SKINS: [(&str, &[u8]); 3] = [
    (NEW_IMAGE, include_bytes!("../assets/dynamax_button.png")),
    ("dynamax_button_glow.bclim", include_bytes!("../assets/dynamax_button_glow.png")),
    ("dynamax_button_off.bclim", include_bytes!("../assets/dynamax_button_off.png")),
];
/// The number of names that one copy of the button adds to the list of the panes.
pub const NAMES_PER_BUTTON: usize = 4;

/// The panes of the Mega Evolution button that stand directly under the root (the button, its glow, its ring and its sparks).
const MEGA_ROOTS: [&str; 4] = ["2b", "2k", "2u", "2m"];
/// The pane of the button.
const BUTTON_PANE: &str = "2b";
const MEGA_IMAGE: &str = "mega_button.bclim";

fn block_of(layout: &Bclyt, name: &str) -> Result<usize, String> {
    layout.nodes().iter().find(|n| layout.name(n.block) == name).map(|n| n.block).ok_or_else(|| format!("The pane {name} is not in the layout."))
}

/// Moves a pane that stands on the bottom of the screen, and makes it smaller around the middle of the bottom.
fn place(layout: &mut Bclyt, block: usize, x: f32) {
    let p = layout.position(block);
    layout.set_position(block, [x + p[0] * BUTTON_SCALE, BOTTOM + (p[1] - BOTTOM) * BUTTON_SCALE, p[2]]);
    let s = layout.scale(block);
    layout.set_scale(block, [s[0] * BUTTON_SCALE, s[1] * BUTTON_SCALE]);
}

/// The picture of a Dynamax button: the icon on the canvas of the Mega Evolution button, as RGBA pixels.
fn icon_pixels(icon: &[u8], size: (usize, usize)) -> Result<Vec<u8>, String> {
    let icon = image::load_from_memory(icon).map_err(|e| e.to_string())?.to_rgba8();
    if (icon.width() as usize, icon.height() as usize) != size {
        return Err(format!("The Dynamax icon must have {} × {} pixels.", size.0, size.1));
    }
    Ok(icon.into_raw())
}

/// Changes a bundle of the move choice: the Mega Evolution button goes left, the Dynamax button comes right.
/// Returns an error when the bundle is not the move choice of the game.
pub fn move_choice_with_dynamax(bundle: &mut Bundle) -> Result<(), String> {
    let file = bundle.darc.find(LAYOUT).ok_or("This is not the move choice.")?;
    let mut layout = Bclyt::parse(&file.data)?;
    if bundle.darc.find(NEW_IMAGE).is_some() {
        return Err("The Dynamax button is already here.".into());
    }
    let mega_image = bundle.darc.find(MEGA_IMAGE).ok_or("The Mega Evolution picture is missing.")?.data.clone();
    let canvas = tex::decode(&mega_image)?;
    for (k, (image_name, icon)) in SKINS.iter().enumerate() {
        let pixels = icon_pixels(icon, (canvas.width, canvas.height))?;
        let new_image = tex::encode(&mega_image, &pixels)?;
        // The copy of the button: it keeps the place of the original, then goes to its own place.
        let button = block_of(&layout, BUTTON_PANE)?;
        let (copy, names) = layout.duplicate(button);
        if names.len() != NAMES_PER_BUTTON {
            return Err(format!("A copy of the button must add {NAMES_PER_BUTTON} names, it adds {}.", names.len()));
        }
        // The number of the pane is the place of its name in the list.
        let pane = bundle.pane_names().len();
        if pane != FIRST_NEW_PANE + k * NAMES_PER_BUTTON {
            return Err("The list of the pane names is not the one of the game.".into());
        }
        for name in &names {
            bundle.add_pane_name(name);
        }
        let picture = layout.subtree(copy).find(|&b| &layout.blocks[b].tag == b"pic1").ok_or("The picture of the button is missing.")?;
        let texture = layout.add_texture(image_name).ok_or("The list of pictures is missing.")?;
        let material = layout.material_index(picture).and_then(|m| layout.copy_material(m)).ok_or("The material of the button is missing.")?;
        layout.set_material_texture(material, texture);
        layout.set_material_index(picture, material);
        place(&mut layout, copy, DYNAMAX_X);
        bundle.darc.add_file(image_name, new_image)?;
    }
    for name in MEGA_ROOTS {
        let block = block_of(&layout, name)?;
        // The original button, not the copy (the copy has other names).
        place(&mut layout, block, MEGA_X);
    }
    bundle.darc.replace(LAYOUT, layout.to_bytes());
    Ok(())
}

/// The archive and the file of the move choice.
const ARCHIVE: usize = 5;
const FILE: usize = 1;
/// The file on the SD card that the plugin reads in place of the file of the game.
const SD_PATH: &str = "layout/5/1.bin";

/// Puts the buttons in the move choice on the SD card. A file that the user already changed on the Layout page keeps its changes.
/// A file that already has the buttons is made again.
pub fn install(dump: &Dump, sd: &SdCard) -> Result<(), String> {
    let original = || -> Result<Bundle, String> {
        let garc = Garc::open(&dump.archive(ARCHIVE))?;
        Bundle::parse(garc.file(FILE, 0).ok_or("The move choice is not in the dump.")?)
    };
    let mut bundle = match sd.read(SD_PATH).map(|bytes| Bundle::parse(&bytes)) {
        // A file that already has the buttons is made again from the game: an old version of it may be wrong.
        Some(Ok(b)) if b.darc.find(NEW_IMAGE).is_none() => b,
        _ => original()?,
    };
    move_choice_with_dynamax(&mut bundle)?;
    sd.write(SD_PATH, &bundle.to_bytes()).map(|_| ())
}

/// Takes the buttons out: removes the file of the SD card when it is the one that [`install`] made. A file that the user also changed
/// is kept (the Layout page can reset it).
pub fn uninstall(sd: &SdCard) -> Result<(), String> {
    let Some(bytes) = sd.read(SD_PATH) else {
        return Ok(());
    };
    if Bundle::parse(&bytes).map(|b| b.darc.find(NEW_IMAGE).is_some()).unwrap_or(false) {
        sd.remove(SD_PATH)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gen6_core::{Dump, Garc};

    /// The move choice with the button is written, read again, and has the new pane, picture and material.
    #[test]
    fn the_move_choice_gets_a_dynamax_button() {
        let Ok(path) = std::env::var("GEN6_DUMP") else {
            return;
        };
        let dump = Dump::open(&path).unwrap();
        let garc = Garc::open(&dump.archive(5)).unwrap();
        let mut bundle = Bundle::parse(garc.file(1, 0).unwrap()).unwrap();
        // The plugin shows and hides the new button by this number: it is the first new name.
        assert_eq!(bundle.pane_names().len(), FIRST_NEW_PANE);
        let before = Bclyt::parse(&bundle.darc.find(LAYOUT).unwrap().data).unwrap();
        move_choice_with_dynamax(&mut bundle).unwrap();
        let again = Bundle::parse(&bundle.to_bytes()).unwrap();
        let after = Bclyt::parse(&again.darc.find(LAYOUT).unwrap().data).unwrap();
        assert_eq!(after.nodes().len(), before.nodes().len() + 4 * SKINS.len());
        assert_eq!(after.materials().len(), before.materials().len() + SKINS.len());
        assert_eq!(after.textures().len(), before.textures().len() + SKINS.len());
        assert_eq!(again.darc.files.len(), bundle.darc.files.len());
        let raw = again.to_raw();
        for (name, _) in SKINS {
            assert!(again.darc.find(name).is_some());
            // The picture is in the folder of the pictures (the folders end after it).
            assert_eq!(again.darc.files.iter().find(|f| f.path.ends_with(name)).unwrap().path, format!("./timg/{name}"));
            assert_eq!(tex::decode(&again.darc.find(name).unwrap().data).unwrap().width, 150);
            // The picture starts at a multiple of 128 bytes, as the other pictures do.
            let data = &again.darc.find(name).unwrap().data;
            let footer = raw.windows(40).rposition(|w| w == &data[data.len() - 40..]).unwrap();
            assert_eq!((footer + 40 - data.len()) % 128, 0);
        }
        // The other files did not change.
        for f in &bundle.darc.files {
            if f.path.ends_with(".bclim") && !SKINS.iter().any(|(n, _)| f.path.ends_with(n)) {
                assert_eq!(again.darc.find(f.path.rsplit('/').next().unwrap()).map(|g| &g.data), Some(&f.data));
            }
        }
        assert_eq!(again.compressed, bundle.compressed);
    }
}

