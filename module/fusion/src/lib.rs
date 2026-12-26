//! The Fusion page of Gen6 Studio: makes a new species from two Pokémon. One keeps its body, the other gives parts (tails, wings).
//! The name, the stats, the types and the abilities come from the page of the fusion on Pokémon Infinite Fusion.

mod colors;
mod graft;
mod make;
mod site;

use gen6_core::Dump;
use gen6_species_base::{names, SPECIES_COUNT};
use gen6_ui::picker::{numbered, picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, textures, widget, Module, Session};
use graft::{Branch, Place};
use make::{Made, Recipe};
use gen6_ui::task::Task;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

/// The battle motions of the preview, with their names.
const POSES: &[(usize, &str)] = &[(0, "Idle"), (8, "Attack"), (17, "Faint")];
const PREVIEW: usize = 440;
const COLUMN: f32 = 330.0;
/// How the player makes the fusion in the game.
const ITEM_HELP: &str = "In the game, use the DNA Splicers on the first Pokémon, then select the second one: the first one becomes the new species, and the save keeps the second one. Use the item again to separate them, with a free place in the party.\nThe save keeps one Pokémon only: one fusion at a time, Kyurem included. Only the normal forms fuse. Shaymin, Tornadus, Thundurus and Landorus cannot be the first Pokémon: they have an item of their own.";

/// A work in a thread and its result, with what it was made from.
struct Job<K, T> {
    key: K,
    result: Receiver<Result<T, String>>,
}

impl<K: Clone + Send + 'static, T: Send + 'static> Job<K, T> {
    fn start(ctx: &egui::Context, key: K, work: impl FnOnce(K) -> Result<T, String> + Send + 'static) -> Self {
        let (sender, result) = channel();
        let (ctx, given) = (ctx.clone(), key.clone());
        std::thread::spawn(move || {
            let _ = sender.send(work(given));
            ctx.request_repaint();
        });
        Job { key, result }
    }

    fn take(&self) -> Option<Result<T, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The work stopped without an answer.".to_string())),
        }
    }
}

/// What the preview shows.
#[derive(Clone, Copy, PartialEq)]
struct View {
    pose: usize,
    shiny: bool,
    yaw: f32,
}

pub struct FusionPage {
    recipe: Recipe,
    view: View,
    /// The bones of the second Pokémon that can start a part, by species.
    branches: Option<(u16, Vec<Branch>)>,
    branches_job: Option<Job<u16, Vec<Branch>>>,
    model: Option<(Recipe, Result<Arc<Made>, String>)>,
    model_job: Option<Job<Recipe, Made>>,
    sheet: Option<((u16, u16), Result<site::Sheet, String>)>,
    sheet_job: Option<Job<(u16, u16), site::Sheet>>,
    picture: Option<(View, egui::TextureHandle)>,
    /// The work of the button "+ Add species".
    adding: Option<Task>,
    status: Option<(bool, String)>,
}

impl Default for FusionPage {
    fn default() -> Self {
        FusionPage {
            // Umbreon with the tails of Ninetales.
            recipe: Recipe { body: 197, parts: 38, settings: graft::Settings::default() },
            view: View { pose: 0, shiny: false, yaw: 2.45 },
            branches: None,
            branches_job: None,
            model: None,
            model_job: None,
            sheet: None,
            sheet_job: None,
            picture: None,
            adding: None,
            status: None,
        }
    }
}

fn species_menu(ui: &mut egui::Ui, id: &str, value: &mut u16) -> bool {
    let name = |n: u16| numbered(n, SPECIES_COUNT, names::SPECIES[usize::from(n) - 1]);
    let shown = name(*value);
    picker(ui, id, &shown, COLUMN - 20.0, value, None, || vec![Group { title: String::new(), entries: (1..=SPECIES_COUNT as u16).map(|n| (n, name(n))).collect() }])
}

fn number(ui: &mut egui::Ui, label: &str, value: &mut f32, factor: f32, min: i32, max: i32) {
    ui.label(label);
    let mut whole = (*value * factor).round() as i32;
    if widget::spin(ui, &mut whole, f64::from(min), f64::from(max)) {
        *value = whole as f32 / factor;
    }
    ui.end_row();
}

impl FusionPage {
    fn take_results(&mut self) {
        if let Some(result) = self.branches_job.as_ref().and_then(Job::take) {
            let species = self.branches_job.take().map_or(0, |j| j.key);
            match result {
                Ok(mut list) => {
                    // The tails come first in the list.
                    list.sort_by_key(|b| !b.tail);
                    if species == self.recipe.parts {
                        self.recipe.settings.parts = list.iter().filter(|b| b.tail).map(|b| b.name.clone()).collect();
                    }
                    self.branches = Some((species, list));
                }
                Err(message) => {
                    self.branches = Some((species, Vec::new()));
                    self.status = Some((false, message));
                }
            }
        }
        if let Some(result) = self.model_job.as_ref().and_then(Job::take) {
            if let Some(job) = self.model_job.take() {
                self.model = Some((job.key, result.map(Arc::new)));
                self.picture = None;
            }
        }
        if let Some(result) = self.sheet_job.as_ref().and_then(Job::take) {
            if let Some(job) = self.sheet_job.take() {
                self.sheet = Some((job.key, result));
            }
        }
    }

    /// Starts what is missing for the choice of the user. One work of each kind runs at a time.
    fn start_work(&mut self, ctx: &egui::Context, dump: &Dump) {
        let parts = self.recipe.parts;
        let known = self.branches.as_ref().is_some_and(|b| b.0 == parts);
        if !known && self.branches_job.is_none() {
            let dump = dump.clone();
            self.branches_job = Some(Job::start(ctx, parts, move |species| make::branches(&dump, species)));
        }
        let changed = self.model.as_ref().is_none_or(|m| m.0 != self.recipe);
        // The bars wait for the end of a drag.
        if known && changed && !self.recipe.settings.parts.is_empty() && self.model_job.is_none() && !ctx.input(|i| i.pointer.primary_down()) {
            let dump = dump.clone();
            self.model_job = Some(Job::start(ctx, self.recipe.clone(), move |recipe| make::build(&dump, &recipe)));
        }
        let pair = (self.recipe.body, self.recipe.parts);
        if self.sheet.as_ref().is_none_or(|s| s.0 != pair) && self.sheet_job.is_none() {
            self.sheet_job = Some(Job::start(ctx, pair, |(first, second)| site::fetch(first, second)));
        }
    }

    fn choices(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.set_width(COLUMN);
            ui.horizontal(|ui| {
                ui.label(widget::title("Body"));
                widget::help(ui, "This Pokémon keeps its body and its motions. On the page of the fusion, it gives the head.");
            });
            let mut body = self.recipe.body;
            if species_menu(ui, "fusion_body", &mut body) {
                self.recipe.body = body;
                self.status = None;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(widget::title("Parts"));
                widget::help(ui, "This Pokémon gives its parts: its tails at first. Check other bones to take wings or something else.");
            });
            let mut parts = self.recipe.parts;
            if species_menu(ui, "fusion_parts", &mut parts) {
                self.recipe.parts = parts;
                self.recipe.settings.parts.clear();
                self.status = None;
            }
            match &self.branches {
                Some((species, list)) if *species == self.recipe.parts => {
                    let chosen = &mut self.recipe.settings.parts;
                    egui::ScrollArea::vertical().id_salt("fusion_bones").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                        for branch in list {
                            let mut on = chosen.contains(&branch.name);
                            if widget::checkbox(ui, &mut on, &branch.name).changed() {
                                if on {
                                    chosen.push(branch.name.clone());
                                } else {
                                    chosen.retain(|n| *n != branch.name);
                                }
                            }
                        }
                    });
                }
                _ => {
                    ui.spinner();
                }
            }
        });
        widget::card(ui, |ui| {
            ui.set_width(COLUMN);
            let settings = &mut self.recipe.settings;
            let mut place = usize::from(settings.place == Place::Back);
            if widget::tabs(ui, "fusion_place", &["At the tail", "On the back"], &mut place) {
                settings.place = if place == 0 { Place::Tail } else { Place::Back };
            }
            ui.add_space(4.0);
            egui::Grid::new("fusion_numbers").num_columns(2).show(ui, |ui| {
                number(ui, "Size (%)", &mut settings.size, 100.0, 25, 250);
                number(ui, "Tilt", &mut settings.tilt, 1.0, -90, 90);
                number(ui, "Forward", &mut settings.forward, 1.0, -60, 60);
                number(ui, "Up", &mut settings.up, 1.0, -60, 60);
            });
            widget::checkbox(ui, &mut settings.recolour, "Colors of the body");
        });
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.set_width(PREVIEW as f32);
            ui.horizontal(|ui| {
                let mut pose = self.view.pose;
                if widget::tabs(ui, "fusion_pose", &POSES.iter().map(|p| p.1).collect::<Vec<_>>(), &mut pose) {
                    self.view.pose = pose;
                }
                widget::checkbox(ui, &mut self.view.shiny, "Shiny");
                if self.model_job.is_some() {
                    ui.spinner();
                }
            });
            let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(PREVIEW as f32), egui::Sense::drag());
            if response.dragged() {
                self.view.yaw += response.drag_delta().x * 0.01;
            }
            match &self.model {
                Some((_, Ok(made))) => {
                    if self.picture.as_ref().is_none_or(|p| p.0 != self.view) {
                        let pixels = made.picture(POSES[self.view.pose.min(POSES.len() - 1)].0, self.view.shiny, self.view.yaw, PREVIEW);
                        let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW, PREVIEW], &pixels);
                        self.picture = Some((self.view, textures::load(ui.ctx(), "fusion_preview", image, egui::TextureOptions::LINEAR)));
                    }
                    if let Some((_, texture)) = &self.picture {
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), color::WHITE);
                    }
                }
                Some((_, Err(message))) => {
                    ui.colored_label(color::amber(), message);
                }
                None => {}
            }
        });
    }

    fn data(&mut self, ui: &mut egui::Ui, session: &Session) {
        widget::card(ui, |ui| {
            ui.set_width(280.0);
            let pair = (self.recipe.body, self.recipe.parts);
            let sheet = self.sheet.as_ref().filter(|s| s.0 == pair);
            let Some((_, found)) = sheet else {
                ui.spinner();
                return;
            };
            let sheet = match found {
                Ok(sheet) => sheet.clone(),
                Err(message) => {
                    ui.colored_label(color::amber(), message);
                    if widget::button(ui, "Try again") {
                        self.sheet = None;
                    }
                    return;
                }
            };
            ui.label(widget::title(&sheet.name));
            let types = gen6_species_base::names::TYPE;
            let type_name = |t: u8| types.get(usize::from(t)).copied().unwrap_or("?");
            let shown = if sheet.types[0] == sheet.types[1] { type_name(sheet.types[0]).to_string() } else { format!("{} / {}", type_name(sheet.types[0]), type_name(sheet.types[1])) };
            ui.label(shown);
            egui::Grid::new("fusion_sheet").num_columns(2).show(ui, |ui| {
                for (label, value) in ["HP", "Attack", "Defense", "Speed", "Sp. Atk", "Sp. Def"].iter().zip(sheet.stats) {
                    ui.label(*label);
                    ui.label(value.to_string());
                    ui.end_row();
                }
                ui.label("Abilities");
                ui.label(sheet.abilities.join(", "));
                ui.end_row();
                ui.label("Hidden");
                ui.label(sheet.hidden_abilities.last().map_or("-", String::as_str));
                ui.end_row();
                ui.label("Height");
                ui.label(format!("{:.1} m", f32::from(sheet.height) / 100.0));
                ui.end_row();
                ui.label("Weight");
                ui.label(format!("{:.1} kg", f32::from(sheet.weight) / 10.0));
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.label(widget::hint(&sheet.entry));
            ui.add_space(8.0);
            let ready = self.model.as_ref().is_some_and(|m| m.0 == self.recipe && m.1.is_ok());
            ui.add_enabled_ui(ready, |ui| {
                let add = ui.horizontal(|ui| {
                    let add = widget::button(ui, "+ Add species");
                    widget::help(ui, ITEM_HELP);
                    add
                });
                if add.inner {
                    let (Some(sd), Some(dump), Some((recipe, Ok(made)))) = (session.sd.as_ref(), session.dump.as_ref(), self.model.as_ref()) else { return };
                    let (sd, dump, recipe, sheet, made) = (sd.clone(), dump.clone(), recipe.clone(), sheet.clone(), made.clone());
                    self.status = None;
                    self.adding = Some(Task::start("Adding the species", move |progress| {
                        let number = make::add(&sd, &dump, &recipe, &sheet, &made, progress)?;
                        let name = |species: u16| names::SPECIES[usize::from(species) - 1];
                        Ok(format!("{} is the species #{number}. In the game, use the DNA Splicers on {}, then select {}.", sheet.name, name(recipe.body), name(recipe.parts)))
                    }));
                }
            });
            if let Some((good, message)) = &self.status {
                ui.colored_label(if *good { color::GREEN } else { color::amber() }, message);
            }
            ui.hyperlink_to("Page of the fusion", site::address(pair.0, pair.1));
        });
    }
}

impl Module for FusionPage {
    fn title(&self) -> &str {
        "Fusion"
    }

    fn icon(&self) -> &str {
        "⊕"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let (Some(dump), true) = (session.dump.as_ref(), session.sd.is_some()) else {
            widget::missing_card(ui, "Open the folder of the game and the folder of the SD card on the Home page.");
            return;
        };
        self.take_results();
        if let Some(status) = self.adding.as_mut().and_then(|task| task.show(ui.ctx())) {
            self.adding = None;
            self.status = Some(status);
        }
        self.start_work(ui.ctx(), dump);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| self.choices(ui));
            ui.vertical(|ui| self.preview(ui));
            ui.vertical(|ui| self.data(ui, session));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each choice of the left column is a stop of the keyboard, and the keys change it.
    #[test]
    fn the_keys_change_each_choice() {
        let mut page = FusionPage { branches: Some((38, vec![Branch { name: "LTailA1".into(), tail: true }])), ..FusionPage::default() };
        page.recipe.settings.parts = vec!["LTailA1".into()];
        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1140.0, 785.0)));
        let frame = |page: &mut FusionPage, active: Option<egui::Id>, key: Option<egui::Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }).into_iter().collect();
            let _ = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                widget::set_page_focus(ctx, true);
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    if let Some(id) = active {
                        widget::set_active_id(ui, id);
                    }
                    page.choices(ui);
                });
            });
        };
        for _ in 0..3 {
            frame(&mut page, None, None);
        }
        let stops = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
        // Two species, one bone, two places, four numbers and the colors.
        assert!(stops.len() >= 10, "{} stops", stops.len());
        let start = page.recipe.clone();
        let mut seen = [false; 4];
        for stop in &stops {
            for key in [egui::Key::Enter, egui::Key::ArrowUp, egui::Key::Escape] {
                frame(&mut page, Some(stop.id), None);
                frame(&mut page, Some(stop.id), Some(key));
                frame(&mut page, Some(stop.id), None);
                let now = &page.recipe.settings;
                seen[0] |= now.recolour != start.settings.recolour;
                seen[1] |= now.place != start.settings.place;
                seen[2] |= now.size != start.settings.size;
                seen[3] |= now.parts != start.settings.parts;
                // The list of bones stays for the next stop.
                page.recipe.parts = 38;
                page.branches = Some((38, vec![Branch { name: "LTailA1".into(), tail: true }]));
            }
        }
        assert_eq!(seen, [true; 4], "colors, place, size, bones");
    }

    /// The whole fusion with a real dump: `GEN6_DUMP=<romfs> cargo test -p gen6-fusion -- --ignored`.
    #[test]
    #[ignore]
    fn a_fusion_is_made_from_the_dump() {
        let dump = Dump::open(&std::env::var("GEN6_DUMP").unwrap()).unwrap();
        gen6_core::game::Game::set_current(dump.game());
        let out = std::env::var("GEN6_OUT").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string());
        for (body, parts, place) in [(197u16, 38u16, Place::Tail), (59, 6, Place::Back)] {
            let found = make::branches(&dump, parts).unwrap();
            println!("{parts}: {:?}", found.iter().map(|b| &b.name).collect::<Vec<_>>());
            let chosen = found.iter().filter(|b| if place == Place::Tail { b.tail } else { b.name.ends_with("Feeler1") }).map(|b| b.name.clone()).collect();
            let recipe = Recipe { body, parts, settings: graft::Settings { parts: chosen, place, ..graft::Settings::default() } };
            let made = make::build(&dump, &recipe).unwrap();
            for (pose, shiny) in [(0, false), (8, false), (0, true)] {
                let pixels = made.picture(pose, shiny, 2.45, 500);
                image::RgbaImage::from_raw(500, 500, pixels).unwrap().save(format!("{out}/{body}_{parts}_{pose}_{shiny}.png")).unwrap();
            }
        }
        // The new species, on an empty SD card.
        let folder = std::path::Path::new(&out).join("sd");
        std::fs::create_dir_all(&folder).unwrap();
        let sd = gen6_core::SdCard::open(&folder.to_string_lossy()).unwrap();
        let sheet = site::fetch(197, 38).unwrap();
        println!("{sheet:?}");
        let found = make::branches(&dump, 38).unwrap();
        let recipe = Recipe { body: 197, parts: 38, settings: graft::Settings { parts: found.iter().filter(|b| b.tail).map(|b| b.name.clone()).collect(), ..graft::Settings::default() } };
        let made = make::build(&dump, &recipe).unwrap();
        let progress = gen6_ui::task::Progress::default();
        let number = make::add(&sd, &dump, &recipe, &sheet, &made, &progress).unwrap();
        // A second time changes the same species.
        assert_eq!(make::add(&sd, &dump, &recipe, &sheet, &made, &progress).unwrap(), number);
        println!("added as {number}");
    }
}
