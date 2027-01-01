//! The panel of Build > Tall grass: the sort of grass, and the model of the user.

use eframe::egui;
use gen6_ui::widget;

use super::draw::TALL_GRASS;
use super::Viewer;
use crate::bch::Texture;
use crate::grass::{self, Sort};

/// The side of the picture of the grass, in pixels.
const PREVIEW: usize = 240;

impl Viewer {
    /// The grass picture of the scenery of the open block. None when the block has no mesh for tall grass.
    fn grass_picture(&self) -> Option<&Texture> {
        self.textures.get(&self.editor.grass_picture()?)
    }

    /// The picture of the tile of grass that is chosen, drawn again when the sort or the grass picture changes.
    fn grass_preview(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let block = self.editor.grass_picture();
        let key = (self.grass_sort, block.clone().unwrap_or_default());
        if self.grass_preview.as_ref().map_or(true, |preview| preview.0 != key) {
            let handle = self.grass_sample().and_then(|sample| grass::picture(&self.arc_dir, key.0, &sample, block.as_deref(), &self.textures, PREVIEW)).map(|pixels| {
                let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW, PREVIEW], &pixels);
                gen6_ui::textures::load(ctx, "grass_preview".to_string(), image, egui::TextureOptions::NEAREST)
            });
            self.grass_preview = Some((key, handle));
        }
        self.grass_preview.as_ref()?.1.clone()
    }

    pub(super) fn grass_ui(&mut self, ui: &mut egui::Ui, redraw: &mut bool) {
        ui.label(egui::RichText::new("Grass").weak());
        let mut sorts = Sort::all();
        if self.grass_custom.is_some() {
            sorts.push(Sort::Custom);
        }
        // The sorts that the grass picture of the map does not have cannot be chosen.
        let there: Vec<Sort> = sorts.iter().copied().filter(|sort| self.grass_picture().map_or(true, |picture| sort.is_in(picture))).collect();
        let mut sort = self.grass_sort;
        let combo = gen6_ui::menu::ComboBox::from_id_salt("grass_sort").selected_text(sort.name()).width(200.0).show_ui(ui, |ui| {
            for &value in &sorts {
                ui.add_enabled_ui(there.contains(&value), |ui| {
                    widget::menu_value(ui, &mut sort, value, value.name()).on_disabled_hover_text("The grass picture of this map does not have it");
                });
            }
        });
        gen6_ui::focus::combo_arrows(ui, &combo.response.on_hover_text("The sort of grass that the brush puts"), &mut sort, &there);
        if sort != self.grass_sort {
            self.choose_grass(sort);
        }
        ui.horizontal(|ui| {
            if widget::button_tip(ui, "Export", "The tile of grass that is chosen, with the grass picture, as a .glb file") {
                self.status = self.export_grass().unwrap_or_else(|e| format!("Cannot export the grass: {e}"));
            }
            if widget::button_tip(ui, "Import", "A .glb file becomes My grass") {
                match self.import_grass() {
                    Ok((message, new_picture)) => {
                        self.status = message;
                        if new_picture {
                            // The pictures of the meshes are sent again to the graphics card.
                            self.rows.clear();
                            *redraw = true;
                        }
                    }
                    Err(e) => self.status = format!("Cannot import the grass: {e}"),
                }
            }
        });
        if let Some(picture) = self.grass_preview(ui.ctx()) {
            ui.add(egui::Image::new(&picture).fit_to_exact_size(egui::vec2(PREVIEW as f32, PREVIEW as f32)));
        }
        if self.editor.grass_picture().is_none() {
            ui.label(widget::hint("The open block has no tall grass model: it cannot take grass."));
        }
        widget::help(ui, "A model of grass stays on one tile, 18 units wide, around the middle of the file, with its foot at height 0. It uses the grass picture: to draw your own grass, change the picture in the file and keep its size. The picture is the one of all the maps with this scenery.");
    }

    fn choose_grass(&mut self, sort: Sort) {
        self.grass_sort = sort;
        self.grass = None;
        self.grass_tool = Some(true);
        match self.grass_sample() {
            Some(sample) => self.draw.object = Some((sample, TALL_GRASS.to_string())),
            None => {
                self.draw.object = None;
                self.status = format!("No {} to copy.", sort.name().to_lowercase());
            }
        }
    }

    fn export_grass(&mut self) -> Result<String, String> {
        let sample = self.grass_sample().ok_or("There is no grass of this sort.")?;
        let picture = self.grass_picture().ok_or("Open a block that has tall grass.")?;
        let bytes = grass::export(&sample, picture)?;
        let name = format!("{}.glb", self.grass_sort.name().to_lowercase().replace(' ', "_"));
        let Some(path) = rfd::FileDialog::new().add_filter("glTF", &["glb"]).set_file_name(name).save_file() else { return Ok("Nothing was written.".into()) };
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!("The grass is in {}.", path.display()))
    }

    /// The message, and true when the grass picture of the scenery changed.
    fn import_grass(&mut self) -> Result<(String, bool), String> {
        let picture = self.grass_picture().ok_or("Open a block that has tall grass.")?.clone();
        let tileset = self.editor.tileset().ok_or("The scenery of this block is not known.")?;
        let Some(path) = rfd::FileDialog::new().add_filter("glTF", &["glb"]).pick_file() else { return Ok(("Nothing was read.".into(), false)) };
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let model = crate::gltf_import::read_triangles(&bytes)?;
        let template = grass::sample(&self.arc_dir, Sort::Grass)?;
        let made = grass::build(&template, &model)?;
        let mut changed = false;
        if let Some(png) = &model.picture {
            let read = image::load_from_memory(png).map_err(|e| format!("the picture of the file: {e}"))?.to_rgba8();
            if read.dimensions() != (picture.width as u32, picture.height as u32) {
                return Err(format!("The picture must stay {} x {}.", picture.width, picture.height));
            }
            if read.as_raw() != &picture.rgba {
                let new = Texture { rgba: read.into_raw(), ..picture };
                grass::write_picture(&self.arc_dir, tileset, &new)?;
                self.textures.insert(new.name.clone(), new);
                self.grass_preview = None;
                changed = true;
            }
        }
        self.grass_custom = Some(made);
        self.grass_preview = None;
        self.choose_grass(Sort::Custom);
        let pictured = if changed { " The grass picture of the scenery is the one of the file." } else { "" };
        Ok((format!("My grass is the model of the file: draw it on the map.{pictured}"), changed))
    }
}
