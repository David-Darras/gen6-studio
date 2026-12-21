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

//! Draws the models of a pack, to look at them: one picture of 4 views for each model and a contact sheet of all the models.
//!
//! Usage: `model_sheet <pack> <folder> [name filter]`
//!
//! The software renderer of the model page draws the pictures: the result is a check, not what the game shows.

use gen6_core::model::{parse_model, parse_textures};
use gen6_core::render::{render_framed, Camera};
use gen6_pack::Pack;
use std::collections::HashMap;
use std::path::Path;

const VIEW: usize = 160;

fn view_of(files: &[Vec<u8>], yaw: f32, shiny: bool) -> Result<Vec<u8>, String> {
    let part = |file: &[u8], index: usize| -> Result<Vec<u8>, String> {
        let bundle = gen6_core::Bundle::parse(file.to_vec())?;
        bundle.resource(index).map(|b| b.to_vec()).ok_or_else(|| "A pack of the model is empty.".to_string())
    };
    let model = parse_model(&part(&files[0], 0)?)?;
    let textures: HashMap<String, gen6_core::model::Texture> = parse_textures(&part(&files[if shiny { 3 } else { 2 }], 0)?)?.into_iter().map(|t| (t.name.clone(), t)).collect();
    let camera = Camera { yaw, ..Camera::default() };
    let frame = gen6_core::render::bounds(&model);
    Ok(render_framed(&model, &textures, &camera, frame, VIEW, VIEW))
}

fn run(args: &[String]) -> Result<String, String> {
    let pack = Pack::open(Path::new(&args[0]))?;
    let folder = Path::new(&args[1]);
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let filter = args.get(2).cloned().unwrap_or_default();
    let names: Vec<String> = pack.model_names().into_iter().filter(|n| n.contains(&filter)).collect();
    let (mut done, mut failed) = (0, Vec::new());
    let columns = 4usize;
    let mut sheet: Vec<(String, image::RgbaImage)> = Vec::new();
    for name in &names {
        let files = match pack.read_model(name) {
            Ok(files) => files,
            Err(e) => {
                failed.push(format!("{name}: {e}"));
                continue;
            }
        };
        let views: Result<Vec<Vec<u8>>, String> = [(std::f32::consts::PI - 0.55, false), (std::f32::consts::PI + 0.9, false), (0.0, false), (std::f32::consts::PI - 0.55, true)]
            .iter()
            .map(|&(yaw, shiny)| view_of(&files, yaw, shiny))
            .collect();
        match views {
            Ok(views) => {
                let mut image = image::RgbaImage::new((VIEW * columns) as u32, VIEW as u32);
                for (k, pixels) in views.iter().enumerate() {
                    let tile = image::RgbaImage::from_raw(VIEW as u32, VIEW as u32, pixels.clone()).ok_or("wrong picture size")?;
                    image::imageops::replace(&mut image, &tile, (k * VIEW) as i64, 0);
                }
                let file = name.replace(['#', ' '], "_");
                image.save(folder.join(format!("{file}.png"))).map_err(|e| e.to_string())?;
                sheet.push((name.clone(), image));
                done += 1;
            }
            Err(e) => failed.push(format!("{name}: {e}")),
        }
    }
    // The contact sheet: the first view of each model, in rows of 8.
    let per_row = 8usize;
    let rows = sheet.len().div_ceil(per_row).max(1);
    let mut contact = image::RgbaImage::from_pixel((per_row * VIEW) as u32, (rows * VIEW) as u32, image::Rgba([40, 40, 48, 255]));
    for (k, (_, image)) in sheet.iter().enumerate() {
        let tile = image::imageops::crop_imm(image, 0, 0, VIEW as u32, VIEW as u32).to_image();
        image::imageops::overlay(&mut contact, &tile, ((k % per_row) * VIEW) as i64, ((k / per_row) * VIEW) as i64);
    }
    contact.save(folder.join("sheet.png")).map_err(|e| e.to_string())?;
    let order: Vec<&str> = sheet.iter().map(|(n, _)| n.as_str()).collect();
    std::fs::write(folder.join("sheet.txt"), order.join("\n")).map_err(|e| e.to_string())?;
    let mut message = format!("{done} models drawn.");
    for f in &failed {
        message.push_str(&format!("\nFAILED {f}"));
    }
    Ok(message)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("Usage: model_sheet <pack> <folder> [name filter]");
        std::process::exit(2);
    }
    match run(&args) {
        Ok(message) => println!("{message}"),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}
