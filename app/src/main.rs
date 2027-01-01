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

//! Gen6 Studio: one window, one page for each module.

use eframe::egui;
use gen6_ui::theme::color;
use gen6_ui::{widget, Module, Session};

/// The width of the side bar, in points.
const SIDE_BAR_WIDTH: f32 = 184.0;

/// The sections of the side bar: the place of their first page in [`App::pages`], and their title. They come from [`App::layout`], where
/// each page names its section: a new page can never shift a section.
fn sections() -> &'static [(usize, &'static str)] {
    static SECTIONS: std::sync::OnceLock<Vec<(usize, &'static str)>> = std::sync::OnceLock::new();
    SECTIONS.get_or_init(|| {
        let mut found: Vec<(usize, &'static str)> = Vec::new();
        for (place, (section, _)) in App::layout().iter().enumerate() {
            if !section.is_empty() && found.last().is_none_or(|(_, last)| last != section) {
                found.push((place, section));
            }
        }
        found
    })
}

struct App {
    modules: Vec<Box<dyn Module>>,
    /// The dump that the pages read. Another one makes new pages.
    pages_of: Option<std::path::PathBuf>,
    current: usize,
    session: Session,
    /// The frames since the start: the window is maximized during the first ones.
    frames: u32,
    /// True when the last click was in the side bar: then the up and down arrows change the page.
    side_bar_focus: bool,
    /// The next page that is drawn out of sight to load its data (see `warm_up`).
    warmed: usize,
    /// True while the window asks, page after page, if it can close with changes that are not saved.
    confirm_close: bool,
    /// The page that the user asked for while the open page has changes that are not saved: the window asks first.
    pending_page: Option<usize>,
    /// The title of the page that the settings file has (it is written when the page changes).
    remembered: String,
    /// The page that the side bar was last scrolled to: it follows the page that is open.
    in_sight: Option<usize>,
    /// The list "Go to a page" (Ctrl+K), while it is open.
    jump: Option<Jump>,
    /// The page history.
    trail: Trail,
    /// When the open page saves its changes.
    saving: Saving,
}

/// What the application keeps to save the changes of the open page at once.
#[derive(Default)]
struct Saving {
    /// The time of the last key or click.
    touched: f64,
    /// The last save did not work: the next key or click tries again.
    failed: bool,
}

/// The wait after a key, then after a key in a text field, before the changes are saved. A click saves at once.
const AFTER_A_KEY: f64 = 0.5;
const AFTER_TYPING: f64 = 1.2;

/// A step of the page history: a page and the entry that it showed.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Place {
    page: usize,
    entry: Option<usize>,
}

/// How the user goes to a page.
#[derive(Clone, Copy)]
enum Way {
    /// A click, the list "Go to a page" or a link.
    New,
    /// The up and down arrows of the side bar.
    Browse,
    Back,
    Forward,
}

/// The page history, as in a web browser.
#[derive(Default)]
struct Trail {
    back: Vec<Place>,
    forward: Vec<Place>,
    /// The step that waits for the answer to the question about unsaved changes: the way, the entry to show and where the user was.
    waiting: Option<(Way, Option<usize>, Place)>,
    /// True while the open page was only passed by with the arrows of the side bar: it is not a step of the history.
    passed: bool,
}

/// The most steps that the page history keeps.
const HISTORY_LENGTH: usize = 64;

/// The state of the list "Go to a page".
#[derive(Default)]
struct Jump {
    /// What the user typed.
    search: String,
    /// The chosen line, among the pages that the search shows.
    at: usize,
}

/// A line of the list "Go to a page" that is not a page: a Pokémon, a move, an item or an ability, with the page that shows it.
struct EntryHit {
    page: &'static str,
    entry: usize,
    name: String,
}

/// The most lines of entries that the list shows.
const MAX_ENTRY_HITS: usize = 40;

/// The Pokémon, moves, items and abilities whose name has the typed text. The names that start with it come first. Nothing for a text
/// of one letter: it would match nearly everything.
fn entry_hits(wanted: &str) -> Vec<EntryHit> {
    if wanted.chars().count() < 2 {
        return Vec::new();
    }
    let mut starts = Vec::new();
    let mut inside = Vec::new();
    let mut check = |page: &'static str, entry: usize, name: String| {
        let simple = gen6_ui::picker::simple(&name);
        if simple.starts_with(wanted) {
            starts.push(EntryHit { page, entry, name });
        } else if simple.contains(wanted) {
            inside.push(EntryHit { page, entry, name });
        }
    };
    for species in 1..=gen6_species_base::SPECIES_COUNT {
        check("Species", gen6_species_base::form_key(species, 0) as usize, gen6_species_base::species_name(species));
    }
    for (place, name) in gen6_species_base::live::moves().iter().enumerate() {
        check("Move", place + 1, name.clone());
    }
    for (place, name) in gen6_species_base::live::items().iter().enumerate() {
        check("Item", place + 1, name.clone());
    }
    for (place, name) in gen6_species_base::live::abilities().iter().enumerate() {
        check("Ability", place + 1, name.clone());
    }
    starts.extend(inside);
    starts.truncate(MAX_ENTRY_HITS);
    starts
}

/// The section of the side bar that holds a page, when it is in one.
fn section_of(place: usize) -> &'static str {
    sections().iter().rev().find(|(first, _)| *first <= place).map_or("", |(_, title)| title)
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // The mode of the last run (light or dark), before the window gets its colors.
        color::set_dark(gen6_core::remembered_dark());
        gen6_ui::theme::apply(&cc.egui_ctx);
        // The World page draws in 3D with the graphics of the window.
        if let Some(state) = cc.wgpu_render_state.clone() {
            cc.egui_ctx.data_mut(|d| d.insert_temp(egui::Id::new(gen6_overworld::RENDER_STATE_KEY), state));
        }
        // The menus of the languages start with the language of the save: the pages ask for it when they are made.
        let session = Session::restore();
        gen6_ui::language::set_preferred(session.save_file.as_deref().and_then(gen6_save::language_of));
        let modules = Self::pages();
        // The page of the last run opens, then GEN6_PAGE=2 opens the third page at once (to test a page without clicking).
        let last = gen6_core::remembered_page().and_then(|title| modules.iter().position(|m| m.title() == title));
        let current = std::env::var("GEN6_PAGE").ok().and_then(|v| v.parse::<usize>().ok()).filter(|&i| i < modules.len()).or(last).unwrap_or(0);
        let pages_of = session.dump.as_ref().map(|dump| dump.root().to_path_buf());
        App { modules, pages_of, current, session, frames: 0, side_bar_focus: true, warmed: 0, confirm_close: false,
            pending_page: None, remembered: String::new(), in_sight: None, jump: None, trail: Trail::default(), saving: Saving::default() }
    }

    /// All the pages, new and empty, each with the title of its section. The first one is Home, which has none. A section is the run of
    /// pages with the same title: to add a page, write it in the right run with the title of its section.
    fn layout() -> Vec<(&'static str, Box<dyn Module>)> {
        vec![
            ("", Box::new(gen6_home::Home::default())),
            // Tools. The save of the player is used all the time: it comes first.
            ("Tools", Box::new(gen6_save::SavePage::default())),
            ("Tools", Box::new(gen6_versions::VersionsPage::default())),
            ("Tools", Box::new(gen6_feature::FeaturePage::default())),
            ("Tools", Box::new(gen6_menu::MenuPage::default())),
            ("Tools", Box::new(gen6_check::ChangesPage::default())),
            ("Tools", Box::new(gen6_check::CheckPage::default())),
            ("Tools", Box::new(gen6_packs::Packs::default())),
            ("Tools", Box::new(gen6_fusion::FusionPage::default())),
            ("Tools", Box::new(gen6_archive::Archive::default())),
            // Database.
            ("Database", Box::new(gen6_species::Species::default())),
            ("Database", Box::new(gen6_move::Move::default())),
            ("Database", Box::new(gen6_ability::Ability::default())),
            ("Database", Box::new(gen6_item::Item::default())),
            ("Database", Box::new(gen6_type::Type::default())),
            ("Database", Box::new(gen6_status::StatusPage::default())),
            ("Database", Box::new(gen6_nature::Nature::default())),
            ("Database", Box::new(gen6_leveling_rate::LevelingRate::default())),
            ("Database", Box::new(gen6_formula::Formula::default())),
            ("Database", Box::new(gen6_machine::MachinePage::default())),
            // Overworld.
            ("Overworld", Box::new(gen6_overworld::Overworld::default())),
            ("Overworld", Box::new(gen6_zone::ZonePage::default())),
            ("Overworld", Box::new(gen6_encounter::EncounterPage::default())),
            ("Overworld", Box::new(gen6_trainer::Trainer::default())),
            ("Overworld", Box::new(gen6_fixed::FixedPage::default())),
            ("Overworld", Box::new(gen6_player::PlayerPage::default())),
            ("Overworld", Box::new(gen6_soaring::SoaringPage::default())),
            ("Overworld", Box::new(gen6_character::Character::default())),
            ("Overworld", Box::new(gen6_special_motion::SpecialMotionPage::default())),
            ("Overworld", Box::new(gen6_weather::WeatherPage::overworld())),
            ("Overworld", Box::new(gen6_sky::SkyPage::default())),
            ("Overworld", Box::new(gen6_script::ScriptPage::default())),
            ("Overworld", Box::new(gen6_story::StoryPage::default())),
            ("Overworld", Box::new(gen6_scene::ScenePage::default())),
            ("Overworld", Box::new(gen6_hidden_item::HiddenItemPage::default())),
            ("Overworld", Box::new(gen6_berry_tree::BerryTreePage::default())),
            ("Overworld", Box::new(gen6_shop::ShopPage::default())),
            ("Overworld", Box::new(gen6_amie::AmiePage::default())),
            ("Overworld", Box::new(gen6_training::TrainingPage::default())),
            // Battle.
            ("Battle", Box::new(gen6_choreography::Choreography::with_viewer(Box::new(gen6_stage::StageViewer::default())))),
            ("Battle", Box::new(gen6_effect::EffectPage::default())),
            ("Battle", Box::new(gen6_battle::BattlePage::default())),
            ("Battle", Box::new(gen6_weather::WeatherPage::battle())),
            ("Battle", Box::new(gen6_camera::CameraPage::default())),
            ("Battle", Box::new(gen6_maison::MaisonPage::default())),
            ("Battle", Box::new(gen6_contest::ContestPage::default())),
            ("Battle", Box::new(gen6_training_battle::TrainingBattlePage::default())),
            // Look and sound.
            ("Look and sound", Box::new(gen6_font::FontPage::default())),
            ("Look and sound", Box::new(gen6_music::MusicPage::default())),
            ("Look and sound", Box::new(gen6_layout::LayoutPage::default())),
            ("Look and sound", Box::new(gen6_choreography::Choreography::cutscenes_with_viewer(Box::new(gen6_stage::CutsceneViewer::default())))),
            ("Look and sound", Box::new(gen6_title::TitlePage::default())),
        ]
    }

    /// All the pages, new and empty, in the order of the side bar.
    fn pages() -> Vec<Box<dyn Module>> {
        Self::layout().into_iter().map(|(_, page)| page).collect()
    }

    /// After "Start from zero" or the restore of a version: the pages keep a copy of the files in memory, so they are made again (Home
    /// and Versions stay, they show the result).
    fn forget_erased_files(&mut self) {
        static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let count = gen6_core::erase_count();
        if SEEN.swap(count, std::sync::atomic::Ordering::Relaxed) == count {
            return;
        }
        for (old, new) in self.modules.iter_mut().zip(Self::pages()) {
            if !matches!(old.title(), "Home" | "Versions") {
                *old = new;
            }
        }
        self.warmed = 0;
    }

    /// After a removal in the studio: the save of the game loses what is gone, and a window says what changed.
    fn clean_the_save(&mut self, ctx: &egui::Context) {
        static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let notice = egui::Id::new("save_cleaned");
        let count = gen6_core::removal_count();
        if SEEN.swap(count, std::sync::atomic::Ordering::Relaxed) != count {
            if let (Some(dump), Some(sd)) = (&self.session.dump, &self.session.sd) {
                match gen6_save::clean_files(dump, sd, self.session.save_file.as_deref()) {
                    Ok(Some(done)) => ctx.data_mut(|data| data.insert_temp(notice, done)),
                    Ok(None) => {}
                    Err(message) => ctx.data_mut(|data| data.insert_temp(notice, format!("The save was not cleaned: {message}"))),
                }
            }
        }
        let Some(text) = ctx.data(|data| data.get_temp::<String>(notice)) else { return };
        let mut close = false;
        egui::Window::new("Save").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(text);
            close = widget::button(ui, "OK");
        });
        if close {
            ctx.data_mut(|data| data.remove::<String>(notice));
        }
    }

    fn side_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::none().fill(color::surface()).inner_margin(egui::Margin::same(14.0)).stroke(egui::Stroke::new(1.0_f32, color::border()));
        egui::SidePanel::left("side_bar").exact_width(SIDE_BAR_WIDTH).resizable(false).frame(frame).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Gen6 Studio").strong().size(22.0).color(color::ACCENT));
            ui.label(widget::hint("Created By ZettaD"));
            // The version, and a small button on the same line: it changes the colors only (light or dark), and the choice is kept.
            ui.horizontal(|ui| {
                ui.label(widget::hint(&format!("v{}", gen6_core::VERSION)));
                let (label, hint) = if color::is_dark() { ("Light", "Changes the colors to the light mode.") } else { ("Dark", "Changes the colors to the dark mode.") };
                if ui.add(egui::Button::new(egui::RichText::new(label).size(11.0)).small()).on_hover_text(hint).clicked() {
                    color::set_dark(!color::is_dark());
                    gen6_core::save_dark(color::is_dark());
                    gen6_ui::theme::apply_mode(ctx);
                }
            });
            ui.add_space(8.0);
            // A button for the mouse: the keys use Ctrl+K, so it does not take the focus of the page.
            let button = ui.add(egui::Button::new("Go to...").min_size(egui::vec2(ui.available_width(), 0.0)).shortcut_text("Ctrl+K"));
            if button.on_hover_text("Opens a list of all the pages, Pokémon, moves, items and abilities: type a part of a name, then Enter.").clicked() {
                self.jump = Some(Jump::default());
            }
            // The page history, for the mouse: the keys use Alt+Left and Alt+Right.
            let mut step = None;
            ui.horizontal(|ui| {
                let size = egui::vec2((ui.available_width() - ui.spacing().item_spacing.x) / 2.0, 0.0);
                let back = ui.add_enabled(!self.trail.back.is_empty(), egui::Button::new("← Back").min_size(size));
                if back.on_hover_text("The page that was open before (Alt+Left).").clicked() {
                    step = Some(Way::Back);
                }
                let forward = ui.add_enabled(!self.trail.forward.is_empty(), egui::Button::new("Forward →").min_size(size));
                if forward.on_hover_text("The page that Back left (Alt+Right).").clicked() {
                    step = Some(Way::Forward);
                }
            });
            if let Some(way) = step {
                self.history_step(ctx, way);
            }
            ui.add_space(6.0);
            // The buttons scroll when the window is too low for all the pages.
            let height = ui.available_height().max(80.0);
            let mut clicked = None;
            egui::ScrollArea::vertical().id_salt("side_bar_scroll").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                let mut section = "";
                for (i, module) in self.modules.iter().enumerate().filter(|(_, module)| module.in_game()) {
                    let title = section_of(i);
                    if title != section {
                        section = title;
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new(title.to_uppercase()).size(11.0).strong().color(color::muted()));
                        ui.add_space(2.0);
                    }
                    let selected = i == self.current;
                    let response = widget::side_button(ui, module.icon(), module.side_name(), selected);
                    if response.clicked() {
                        clicked = Some(i);
                    }
                    // The open page comes in sight when it changes (with the arrows, the list "Go to a page" or a link of a page).
                    if selected && self.in_sight != Some(i) {
                        self.in_sight = Some(i);
                        ui.scroll_to_rect(response.rect, None);
                    }
                    if selected && self.side_bar_focus {
                        widget::glow(ui, response.rect, 10.0);
                    }
                }
            });
            if let Some(i) = clicked {
                self.side_bar_focus = true;
                self.go_to(ctx, i);
            }
        });
    }

    /// The list "Go to a page": Ctrl+K opens it, a search box narrows it, Up and Down choose, Enter opens the page and Escape
    /// closes the list. It takes these keys before the side bar and the page see them.
    fn jump_list(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            self.jump = match self.jump {
                Some(_) => None,
                None => Some(Jump::default()),
            };
        }
        let Some(mut jump) = self.jump.take() else { return };
        let (down, up, enter, escape) = ctx.input_mut(|i| {
            let mut key = |key| i.consume_key(egui::Modifiers::NONE, key);
            (key(egui::Key::ArrowDown), key(egui::Key::ArrowUp), key(egui::Key::Enter), key(egui::Key::Escape))
        });
        let wanted = gen6_ui::picker::simple(&jump.search);
        let found: Vec<usize> = (0..self.modules.len()).filter(|&i| self.modules[i].in_game() && gen6_ui::picker::simple(self.modules[i].title()).contains(&wanted)).collect();
        let entries = if self.session.missing().is_none() { entry_hits(&wanted) } else { Vec::new() };
        let total = found.len() + entries.len();
        if down {
            jump.at += 1;
        }
        if up {
            jump.at = jump.at.saturating_sub(1);
        }
        jump.at = jump.at.min(total.saturating_sub(1));
        let mut chosen = if enter { found.get(jump.at).copied() } else { None };
        let mut chosen_entry: Option<(&'static str, usize)> = if enter && jump.at >= found.len() { entries.get(jump.at - found.len()).map(|hit| (hit.page, hit.entry)) } else { None };
        let mut open = true;
        egui::Window::new("Go to...").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 70.0]).open(&mut open).show(ctx, |ui| {
            ui.set_width(320.0);
            let field = ui.add(egui::TextEdit::singleline(&mut jump.search).hint_text("A page, a Pokémon, a move, an item or an ability").desired_width(f32::INFINITY));
            field.request_focus();
            if field.changed() {
                jump.at = 0;
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("jump_list").max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                for (line, &place) in found.iter().enumerate() {
                    let module = &self.modules[place];
                    ui.horizontal(|ui| {
                        let row = ui.selectable_label(line == jump.at, format!("{}  {}", module.icon(), module.title()));
                        ui.label(widget::hint(section_of(place)));
                        if (down || up) && line == jump.at {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            chosen = Some(place);
                        }
                    });
                }
                for (line, hit) in entries.iter().enumerate() {
                    let line = found.len() + line;
                    ui.horizontal(|ui| {
                        let row = ui.selectable_label(line == jump.at, &hit.name);
                        ui.label(widget::hint(hit.page));
                        if (down || up) && line == jump.at {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            chosen_entry = Some((hit.page, hit.entry));
                        }
                    });
                }
                if total == 0 {
                    ui.label(widget::hint("Nothing has this name."));
                }
            });
        });
        if let Some((page, entry)) = chosen_entry {
            if let Some(place) = self.modules.iter().position(|module| module.title() == page) {
                self.side_bar_focus = false;
                self.go(ctx, place, Some(entry), Way::New);
            }
        } else if let Some(place) = chosen {
            self.side_bar_focus = false;
            self.go_to(ctx, place);
        } else if open && !escape {
            self.jump = Some(jump);
        }
    }

    /// Draws one page that is not open, out of sight, at each frame once the window is ready. Each page reads its files and
    /// makes its textures the first time that it is drawn, which takes a few seconds for the big ones: this way the wait
    /// is at the start and the click on a page is quick. It waits while the user does something: a big page stops the window for a moment.
    fn warm_up(&mut self, ctx: &egui::Context) {
        if self.frames < 12 || self.session.missing().is_some() {
            return;
        }
        if self.warmed >= self.modules.len() {
            return;
        }
        const QUIET: f64 = 1.0;
        let last_input = egui::Id::new("last_input");
        let (now, is_busy) = ctx.input(|i| (i.time, !i.events.is_empty() || i.pointer.any_down()));
        if is_busy {
            ctx.data_mut(|data| data.insert_temp(last_input, now));
        }
        if let Some(wait) = ctx.data(|data| data.get_temp::<f64>(last_input)).map(|last| last + QUIET - now).filter(|wait| *wait > 0.0) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        if self.warmed == self.current {
            self.warmed += 1;
        }
        let place = self.warmed;
        let Some(module) = self.modules.get_mut(place) else { return };
        self.warmed += 1;
        if !module.in_game() {
            ctx.request_repaint();
            return;
        }
        let session = &mut self.session;
        let (was, size) = (session.focus_page, egui::vec2(1300.0, 800.0));
        session.focus_page = false;
        widget::isolated(ctx, || {
            widget::set_page_focus(ctx, false);
            egui::Area::new(egui::Id::new(("warm_up", place))).order(egui::Order::Background).fixed_pos(egui::pos2(-20000.0, -20000.0)).constrain(false).interactable(false).show(ctx, |ui| {
                ui.set_invisible();
                ui.set_min_size(size);
                ui.set_max_size(size);
                module.ui(ui, session);
            });
        });
        session.focus_page = was;
        ctx.request_repaint();
    }

    /// The titles of the pages that have changes that are not saved.
    fn unsaved_pages(&self) -> Vec<&str> {
        self.modules.iter().filter(|module| module.unsaved()).map(|module| module.title()).collect()
    }

    /// The page before (`step` -1) or after (`step` 1) the open one in the side bar, past the pages that the game does not have.
    fn neighbour(&self, step: isize) -> usize {
        let count = self.modules.len() as isize;
        (1..count).map(|n| (self.current as isize + step * n).rem_euclid(count) as usize).find(|&place| self.modules[place].in_game()).unwrap_or(self.current)
    }

    /// Opens another page. When the open page has changes that are not saved, the window asks first (see [`App::page_guard`]).
    fn go_to(&mut self, ctx: &egui::Context, target: usize) {
        self.go(ctx, target, None, Way::New);
    }

    /// [`App::go_to`] with the entry that the page must show and the way, for the page history.
    fn go(&mut self, ctx: &egui::Context, target: usize, entry: Option<usize>, way: Way) {
        if target >= self.modules.len() || !self.modules[target].in_game() {
            return;
        }
        if target == self.current {
            match way {
                Way::Back => drop(self.trail.back.pop()),
                Way::Forward => drop(self.trail.forward.pop()),
                Way::New | Way::Browse => {}
            }
            if let Some(entry) = entry {
                self.modules[target].show_entry(entry);
            }
            return;
        }
        let here = Place { page: self.current, entry: self.modules[self.current].entry() };
        if !self.modules[self.current].manual_save() {
            self.save_page(ctx, self.current);
        }
        if self.modules[self.current].unsaved() {
            self.pending_page = Some(target);
            self.trail.waiting = Some((way, entry, here));
        } else {
            self.arrive(ctx, target, entry, way, here);
        }
        ctx.request_repaint();
    }

    /// Shows the page and writes the step in the page history.
    fn arrive(&mut self, ctx: &egui::Context, target: usize, entry: Option<usize>, way: Way, here: Place) {
        let trail = &mut self.trail;
        match way {
            Way::New | Way::Browse => {
                if !(matches!(way, Way::Browse) && trail.passed) {
                    trail.back.push(here);
                }
                trail.forward.clear();
            }
            Way::Back => {
                trail.back.pop();
                trail.forward.push(here);
            }
            Way::Forward => {
                trail.forward.pop();
                trail.back.push(here);
            }
        }
        trail.passed = matches!(way, Way::Browse);
        // The arrows that come back to the page where they started make no step.
        while trail.passed && trail.back.last().is_some_and(|place| place.page == target) {
            trail.back.pop();
        }
        if trail.back.len() > HISTORY_LENGTH {
            trail.back.remove(0);
        }
        self.current = target;
        if let Some(entry) = entry {
            self.modules[target].show_entry(entry);
        }
        ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::new("gen6_active_widget")));
    }

    /// Goes to the page that was open before, or comes back from it.
    fn history_step(&mut self, ctx: &egui::Context, way: Way) {
        let steps = if matches!(way, Way::Back) { &self.trail.back } else { &self.trail.forward };
        if let Some(&place) = steps.last() {
            self.go(ctx, place.page, place.entry, way);
        }
    }

    /// Alt+Left and Alt+Right, or the two side buttons of the mouse: the page history.
    fn history_keys(&mut self, ctx: &egui::Context) {
        if self.jump.is_some() || self.pending_page.is_some() {
            return;
        }
        let (back, forward) = ctx.input_mut(|i| {
            let back = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft) || i.pointer.button_pressed(egui::PointerButton::Extra1);
            let forward = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight) || i.pointer.button_pressed(egui::PointerButton::Extra2);
            (back, forward)
        });
        if back {
            self.history_step(ctx, Way::Back);
        } else if forward {
            self.history_step(ctx, Way::Forward);
        }
    }

    /// Forgets the changes of a page: the page reads its files again, or it is made again from zero.
    fn discard(&mut self, place: usize) {
        if !self.modules[place].discard_changes() {
            let mut fresh = Self::pages();
            self.modules[place] = fresh.swap_remove(place);
        }
    }

    /// Saves the changes of a page, when it has some.
    fn save_page(&mut self, ctx: &egui::Context, place: usize) {
        if self.modules[place].unsaved() {
            self.modules[place].save_changes(ctx, &mut self.session);
        }
    }

    /// Saves the changes of the open page at once: at the release of a click, and a moment after the keys (longer while the user types
    /// in a text field). A save that did not work is tried again after the next key or click; the page shows the problem.
    fn auto_save(&mut self, ctx: &egui::Context) {
        let (now, held, key, click) = ctx.input(|i| {
            let key = i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut));
            (i.time, i.pointer.any_down(), key, i.pointer.any_released())
        });
        if key || held {
            self.saving.touched = now;
        }
        if key || click {
            self.saving.failed = false;
        }
        if click {
            self.saving.touched = f64::NEG_INFINITY;
        }
        if self.modules[self.current].manual_save() {
            return;
        }
        if self.pending_page.is_some() || self.confirm_close || !self.modules[self.current].unsaved() {
            if !self.modules[self.current].unsaved() {
                widget::forget_automatic_save(ctx);
            }
            return;
        }
        if self.saving.failed || held {
            return;
        }
        let wait = if ctx.wants_keyboard_input() { AFTER_TYPING } else { AFTER_A_KEY };
        let left = self.saving.touched + wait - now;
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        self.modules[self.current].save_changes(ctx, &mut self.session);
        self.saving.failed = self.modules[self.current].unsaved();
        ctx.request_repaint();
    }

    /// Asks a question about a page with changes that are not saved: Save, Don't save or Cancel. Gives the answer, then None while
    /// the window waits. Save writes the page; when a problem stops it, the answer is Cancel (the page shows the problem).
    fn ask(&mut self, ctx: &egui::Context, place: usize) -> Option<widget::Unsaved> {
        let title = self.modules[place].title().to_string();
        let answer = widget::ask_window(ctx, &format!("the page {title}"))?;
        match answer {
            widget::Unsaved::Save => {
                self.modules[place].save_changes(ctx, &mut self.session);
                if self.modules[place].unsaved() {
                    return Some(widget::Unsaved::Stay);
                }
            }
            widget::Unsaved::Discard => self.discard(place),
            widget::Unsaved::Stay => {}
        }
        Some(answer)
    }

    /// The question before another page opens (see [`App::go_to`]).
    /// The user opened another game: the pages kept the data of the one before, so they are made again. Home stays. The other
    /// pages saved their changes when the user left them.
    fn follow_the_game(&mut self, ctx: &egui::Context) {
        let open = self.session.dump.as_ref().map(|dump| dump.root().to_path_buf());
        if open == self.pages_of {
            return;
        }
        if self.pages_of.is_some() {
            let mut fresh = Self::pages();
            std::mem::swap(&mut fresh[0], &mut self.modules[0]);
            self.modules = fresh;
            self.trail = Trail::default();
            self.pending_page = None;
            self.warmed = 0;
            ctx.request_repaint();
        }
        self.pages_of = open;
    }

    fn page_guard(&mut self, ctx: &egui::Context) {
        let Some(target) = self.pending_page else { return };
        match self.ask(ctx, self.current) {
            Some(widget::Unsaved::Stay) => {
                self.pending_page = None;
                self.trail.waiting = None;
            }
            Some(_) => {
                self.pending_page = None;
                let here = Place { page: self.current, entry: None };
                let (way, entry, here) = self.trail.waiting.take().unwrap_or((Way::New, None, here));
                self.arrive(ctx, target, entry, way, here);
                ctx.request_repaint();
            }
            None => {}
        }
    }

    /// When the user closes the window with changes that are not saved, the window stays and asks for each page in turn (the page
    /// is shown behind the question): Save, Don't save or Cancel. Cancel stops the closing.
    fn close_guard(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.confirm_close {
            for place in 0..self.modules.len() {
                if !self.modules[place].manual_save() {
                    self.save_page(ctx, place);
                }
            }
        }
        // Only the changes that could not be saved ask a question.
        if ctx.input(|i| i.viewport().close_requested()) && !self.unsaved_pages().is_empty() && !self.confirm_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
            self.pending_page = None;
        }
        if !self.confirm_close {
            return;
        }
        let Some(place) = self.modules.iter().position(|module| module.unsaved()) else {
            // Every page is saved or left: the window closes.
            self.confirm_close = false;
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_close_now"), true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        self.current = place;
        if let Some(widget::Unsaved::Stay) = self.ask(ctx, place) {
            self.confirm_close = false;
        }
        ctx.request_repaint();
    }

    fn update_ctx(&mut self, ctx: &egui::Context) {
        // The option of the window alone leaves it at its first width: the window is made normal, then
        // maximized again, once it is on the screen.
        self.frames += 1;
        match self.frames {
            3 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false)),
            6 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
            _ => {}
        }
        if self.frames < 10 {
            ctx.request_repaint();
        }
        self.jump_list(ctx);
        // Focus owner: mouse click or keyboard switching.
        if let Some(position) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            self.side_bar_focus = position.x < SIDE_BAR_WIDTH;
        }

        self.history_keys(ctx);
        // A page that the user works in is a step of the page history.
        if !self.side_bar_focus {
            self.trail.passed = false;
        }

        if self.side_bar_focus {
            if !ctx.wants_keyboard_input() {
                let step: isize = ctx.input_mut(|i| {
                    let mut s = 0isize;
                    for mods in [egui::Modifiers::NONE, egui::Modifiers::CTRL, egui::Modifiers::COMMAND] {
                        if i.consume_key(mods, egui::Key::ArrowDown) {
                            s += 1;
                        }
                        if i.consume_key(mods, egui::Key::ArrowUp) {
                            s -= 1;
                        }
                    }
                    s
                });
                if step != 0 {
                    self.go(ctx, self.neighbour(step.signum()), None, Way::Browse);
                }
                let enter_page = ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                        || i.consume_key(egui::Modifiers::CTRL, egui::Key::ArrowRight)
                        || i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowRight)
                });
                if enter_page {
                    self.side_bar_focus = false;
                    ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::new("gen6_active_widget")));
                    ctx.request_repaint();
                }
            }
        } else {
            // The World page uses Escape to cancel a placement: only F6 goes back to the side bar there.
            let escape_free = self.modules.get(self.current).is_some_and(|module| module.title() == "World");
            let key_return = ctx.input_mut(|i| (!escape_free && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) || i.consume_key(egui::Modifiers::NONE, egui::Key::F6));
            if key_return || widget::take_sidebar_focus_request(ctx) {
                self.side_bar_focus = true;
                ctx.request_repaint();
            }
        }

        if let Some(target) = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new("gen6_switch_module"))) {
            self.side_bar_focus = false;
            self.go_to(ctx, target);
        }
        self.page_guard(ctx);
        self.follow_the_game(ctx);

        self.forget_erased_files();
        self.clean_the_save(ctx);
        self.session.focus_page = !self.side_bar_focus && self.jump.is_none();
        widget::set_page_focus(ctx, self.session.focus_page);
        // The dump of another game can be open now: its side bar does not have every page.
        if !self.modules[self.current].in_game() {
            self.current = 0;
        }
        self.side_bar(ctx);
        // The World page uses all the area, for the 3D view.
        let margin = if self.modules.get(self.current).is_some_and(|module| module.title() == "World") { 0.0 } else { 18.0 };
        let frame = egui::Frame::none().fill(color::bg()).inner_margin(egui::Margin::same(margin));
        // The menus of Pokémon, items and moves read the dump and the SD card of the session.
        // The names that the user changed show in every page.
        gen6_species_base::live::refresh(&self.session);
        gen6_species::menus::set_source(&self.session);
        // Another save file gives the menus of the languages another first language.
        let seen = egui::Id::new("gen6_language_save");
        if ctx.data(|d| d.get_temp::<Option<std::path::PathBuf>>(seen)).as_ref() != Some(&self.session.save_file) {
            gen6_ui::language::set_preferred(self.session.save_file.as_deref().and_then(gen6_save::language_of));
            ctx.data_mut(|d| d.insert_temp(seen, self.session.save_file.clone()));
        }
        // The item pictures of the SD card take the place of the ones of the game.
        gen6_ui::item_menu::set_card(self.session.sd.as_ref());
        // The text fields of the game texts read the font of the game from the dump.
        // An archive that the user imported is read in place of the one of the dump, by every page.
        if let (Some(dump), Some(sd)) = (self.session.dump.as_mut(), self.session.sd.as_ref()) {
            let game = dump.game();
            dump.set_layer(Some(gen6_core::mods::romfs_folder(&sd.root(), game)));
        }
        gen6_ui::game_text::set_dump(self.session.dump.as_ref());
        gen6_overworld::set_dump(self.session.dump.as_ref().map(|dump| dump.root()));
        let page = egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            widget::update_navigation(ui);
            if let Some(module) = self.modules.get_mut(self.current) {
                module.ui(ui, &mut self.session);
            }
            widget::focus_from_clicks(ui);
        });
        // A click in the page takes the focus from the side bar.
        let click_in_page = ctx.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| page.response.rect.contains(p)));
        if click_in_page && self.side_bar_focus && ctx.layer_id_at(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default()) == Some(page.response.layer_id) {
            self.side_bar_focus = false;
            ctx.request_repaint();
        }

        if widget::take_sidebar_focus_request(ctx) {
            self.side_bar_focus = true;
            self.session.focus_page = false;
            widget::set_page_focus(ctx, false);
            ctx.request_repaint();
        }

        self.auto_save(ctx);

        // A page asked for another page by its title, maybe for one of its entries.
        if let Some(title) = widget::take_open_page(ctx) {
            let entry = widget::take_open_entry(ctx);
            if let Some(target) = self.modules.iter().position(|module| module.title() == title) {
                self.side_bar_focus = false;
                self.go(ctx, target, entry, Way::New);
            }
        }

        if let Some(target) = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new("gen6_switch_module"))) {
            self.side_bar_focus = false;
            self.go_to(ctx, target);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        gen6_ui::textures::sweep(ctx);
        // The page that is open is kept for the next run.
        if let Some(module) = self.modules.get(self.current) {
            if self.remembered != module.title() {
                self.remembered = module.title().to_string();
                gen6_core::save_page(&self.remembered);
            }
        }
        if !ctx.data(|d| d.get_temp::<bool>(egui::Id::new("gen6_close_now")).unwrap_or(false)) {
            self.close_guard(ctx);
        }
        self.update_ctx(ctx);
        self.warm_up(ctx);
    }
}

/// The logo, as the icon of the window.
fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/logo_256.png")).ok()?.to_rgba8();
    Some(egui::IconData { width: image.width(), height: image.height(), rgba: image.into_raw() })
}

/// Opens the window and runs the application until it closes.
fn run() -> eframe::Result<()> {
    // The files of the studio stay on the computer: the SD card only gets the files that the plugin reads (see `SdCard`). The variable
    // GEN6_WORKSPACE chooses another folder.
    let workspace = std::env::var_os("GEN6_WORKSPACE").map(std::path::PathBuf::from).or_else(gen6_core::default_workspace);
    if let Some(folder) = workspace {
        gen6_core::set_workspace(folder);
    }
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]).with_min_inner_size([720.0, 480.0]).with_title(format!("{} v{} - Created By ZettaD", gen6_core::NAME, gen6_core::VERSION));
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        // The World page draws a 3D scene that needs a depth buffer.
        depth_buffer: 32,
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(gen6_core::NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// The graphics of the window. Vulkan is the default. The variable GEN6_BACKEND (`dx12`, `vulkan` or `gl`) chooses another interface of
/// the graphics card: when the card is reset by the system the window stops with "Parent device is lost".
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut options = eframe::egui_wgpu::WgpuConfiguration::default();
    let backends = match std::env::var("GEN6_BACKEND").ok().as_deref() {
        Some("dx12") => Some(eframe::wgpu::Backends::DX12),
        Some("vulkan") => Some(eframe::wgpu::Backends::VULKAN),
        Some("gl") => Some(eframe::wgpu::Backends::GL),
        _ => Some(eframe::wgpu::Backends::VULKAN),
    };
    if let Some(backends) = backends {
        options.supported_backends = backends;
    }
    options
}

/// The number of times that the window started again after a crash, given by the environment.
const RESTARTS: &str = "GEN6_RESTARTS";

/// Writes the reason of a crash in `crash.log` in the folder of the studio, with the place and the calls.
fn log_crash(info: &std::panic::PanicHookInfo<'_>) {
    let folder = gen6_core::default_workspace().unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&folder);
    let text = format!("{info}
{}

", std::backtrace::Backtrace::force_capture());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("crash.log")) {
        use std::io::Write;
        let _ = file.write_all(text.as_bytes());
    }
}

fn main() -> eframe::Result<()> {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_crash(info);
        default_hook(info);
    }));
    // A window that is left open for a long time can lose the graphics card (the system resets it): the window then stops. The studio
    // starts again at once, at most two times, so the user finds the window again. What was not saved is lost (the window asks
    // before it closes, but a crash cannot ask).
    match std::panic::catch_unwind(run) {
        Ok(result) => result,
        Err(_) => {
            let restarts = std::env::var(RESTARTS).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            if restarts < 2 {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).env(RESTARTS, (restarts + 1).to_string()).spawn();
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The pages that are not open are drawn out of sight one after the other, once, and the keyboard focus of the open page
    /// stays as it was.
    #[test]
    fn the_other_pages_are_loaded_out_of_sight() {
        let mut app = App {
            pages_of: None,
            modules: vec![Box::new(gen6_home::Home::default()), Box::new(gen6_species::Species::default()), Box::new(gen6_item::Item::default())],
            current: 0,
            session: Session::restore(),
            frames: 20,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();
        for _ in 0..6 {
            let _ = ctx.run(Default::default(), |ctx| {
                app.update_ctx(ctx);
                app.warm_up(ctx);
            });
        }
        if app.session.missing().is_none() {
            assert_eq!(app.warmed, 3, "the two other pages were drawn, one at each frame, and then no more");
        }
        assert_eq!(app.current, 0);
    }

    /// With a dump: X and Y leave out the pages of the content that they do not have, the other games show every page.
    #[test]
    fn the_pages_without_content_are_left_out_in_x_and_y() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&root).unwrap();
        let hidden: Vec<String> = App::pages().iter().filter(|page| !page.in_game()).map(|page| page.title().to_string()).collect();
        if gen6_core::game::Game::current().is_x_y() {
            assert_eq!(hidden, ["Soaring", "Berry Trees", "Contests"]);
        } else {
            assert!(hidden.is_empty(), "{hidden:?}");
        }
    }

    /// The list "Go to..." also finds the Pokémon, the moves, the items and the abilities, the names that start with the text first.
    #[test]
    fn the_list_finds_entries_by_name() {
        let hits = entry_hits("pikachu");
        assert!(hits.iter().any(|hit| hit.page == "Species" && hit.entry == gen6_species_base::form_key(25, 0) as usize), "Pikachu is a Pokémon");
        let thunder = entry_hits("thunder");
        assert!(thunder.iter().any(|hit| hit.page == "Move" && hit.name == "Thunder"), "Thunder is a move");
        assert!(thunder.iter().any(|hit| hit.page == "Item" && hit.name == "Thunder Stone"), "Thunder Stone is an item");
        let first = thunder.first().unwrap();
        assert!(gen6_ui::picker::simple(&first.name).starts_with("thunder"), "the names that start with the text come first");
        assert!(entry_hits("p").is_empty(), "one letter finds nothing");
        assert!(entry_hits("an").len() <= MAX_ENTRY_HITS);
    }

    /// A page with a change that is not saved; "Don't save" forgets it. Its save can fail.
    #[derive(Default)]
    struct Changed {
        changed: bool,
        saved: bool,
        fails: bool,
        manual: bool,
    }

    impl Module for Changed {
        fn title(&self) -> &str {
            "Changed"
        }
        fn icon(&self) -> &str {
            "C"
        }
        fn unsaved(&self) -> bool {
            self.changed
        }
        fn manual_save(&self) -> bool {
            self.manual
        }
        fn save_changes(&mut self, _ctx: &egui::Context, _session: &mut Session) {
            self.changed = self.fails;
            self.saved = !self.fails;
        }
        fn discard_changes(&mut self) -> bool {
            self.changed = false;
            true
        }
        fn ui(&mut self, _ui: &mut egui::Ui, _session: &mut Session) {}
    }

    /// A page with entries: it remembers the one that it shows.
    struct Entries {
        title: &'static str,
        shown: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl Module for Entries {
        fn title(&self) -> &str {
            self.title
        }
        fn icon(&self) -> &str {
            "E"
        }
        fn entry(&self) -> Option<usize> {
            Some(self.shown.get())
        }
        fn show_entry(&mut self, entry: usize) {
            self.shown.set(entry);
        }
        fn ui(&mut self, _ui: &mut egui::Ui, _session: &mut Session) {}
    }

    /// A link opens an entry of another page; Alt+Left and Alt+Right go back and forward in the pages, with their entries. The pages
    /// that the arrows of the side bar only pass by are not steps of the history.
    #[test]
    fn links_and_the_page_history() {
        let first = std::rc::Rc::new(std::cell::Cell::new(1));
        let second = std::rc::Rc::new(std::cell::Cell::new(1));
        let mut app = App {
            pages_of: None,
            modules: vec![Box::new(Entries { title: "First", shown: first.clone() }), Box::new(Entries { title: "Second", shown: second.clone() }), Box::new(Changed::default())],
            current: 0,
            session: Session::default(),
            frames: 20,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();
        let frame = |app: &mut App, key: Option<egui::Key>, modifiers: egui::Modifiers| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }).into_iter().collect();
            let _ = ctx.run(egui::RawInput { events, modifiers, ..Default::default() }, |ctx| app.update_ctx(ctx));
        };
        widget::open_entry(&ctx, "Second", 7);
        frame(&mut app, None, egui::Modifiers::NONE);
        assert_eq!((app.current, second.get()), (1, 7), "the link opens the entry");
        first.set(3);
        frame(&mut app, Some(egui::Key::ArrowLeft), egui::Modifiers::ALT);
        assert_eq!((app.current, first.get()), (0, 1), "Back shows the page and the entry that were open");
        second.set(2);
        frame(&mut app, Some(egui::Key::ArrowRight), egui::Modifiers::ALT);
        assert_eq!((app.current, second.get()), (1, 7), "Forward comes back");
        // The arrows of the side bar pass by the pages: Back returns to where they started.
        app.side_bar_focus = true;
        frame(&mut app, Some(egui::Key::ArrowDown), egui::Modifiers::NONE);
        frame(&mut app, Some(egui::Key::ArrowDown), egui::Modifiers::NONE);
        assert_eq!(app.current, 0);
        assert_eq!(app.trail.back.iter().map(|place| place.page).collect::<Vec<_>>(), [0, 1], "the page 2 was only passed by");
        frame(&mut app, Some(egui::Key::ArrowLeft), egui::Modifiers::ALT);
        assert_eq!(app.current, 1);
    }

    /// Every link of the pages names a page that is there.
    #[test]
    fn the_pages_of_the_links_exist() {
        let pages = App::pages();
        for title in ["Species", "Move", "Ability", "Item", "Type", "Leveling Rate", "Choreography", "Effect"] {
            assert!(pages.iter().any(|page| page.title() == title), "{title}");
        }
    }

    /// A change is saved at once: at the next frames, without a button.
    #[test]
    fn a_change_is_saved_at_once() {
        let mut app = App {
            pages_of: None,
            modules: vec![Box::new(Changed { changed: true, ..Default::default() })],
            current: 0,
            session: Session::default(),
            frames: 20,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput { time: Some(10.0), ..Default::default() }, |ctx| app.update_ctx(ctx));
        assert!(app.unsaved_pages().is_empty());
    }

    /// A page that only opens has nothing to save: with the automatic save, it would write files by itself.
    #[test]
    fn a_page_with_its_own_button_keeps_its_changes() {
        let mut app = App {
            pages_of: None,
            modules: vec![Box::new(Changed { changed: true, manual: true, ..Default::default() })],
            current: 0,
            session: Session::default(),
            frames: 20,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput { time: Some(10.0), ..Default::default() }, |ctx| app.update_ctx(ctx));
        assert_eq!(app.unsaved_pages(), ["Changed"]);
    }

    /// A page that only opens has nothing to save: with the automatic save, it would write files by itself.
    #[test]
    fn a_page_that_opens_writes_nothing() {
        let Ok(dump) = std::env::var("GEN6_DUMP") else { return };
        let card = std::env::temp_dir().join(format!("gen6_opens_{}", std::process::id()));
        std::fs::create_dir_all(&card).unwrap();
        let mut session = Session::default();
        session.dump = Some(gen6_core::Dump::open(&dump).unwrap());
        session.sd = Some(gen6_core::SdCard::open_with(card.to_str().unwrap(), None).unwrap());
        let before = files(&card);
        let mut app = App {
            pages_of: None,
            modules: App::pages(),
            current: 0,
            session,
            frames: 20,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let mut wrong = Vec::new();
        for place in 0..app.modules.len() {
            let ctx = egui::Context::default();
            app.current = place;
            for frame in 0..8 {
                let input = egui::RawInput { time: Some(frame as f64), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() };
                let _ = ctx.run(input, |ctx| app.update_ctx(ctx));
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            if app.modules[place].unsaved() || files(&card) != before {
                wrong.push(app.modules[place].title().to_string());
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&card);
        assert!(wrong.is_empty(), "these pages have something to save as soon as they open: {wrong:?}");
    }

    /// The files of a folder and of its folders.
    fn files(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.push(path);
            }
        }
        found.sort();
        found
    }

    /// Another page does not open while the open page has a change that cannot be saved: the window asks first.
    #[test]
    fn another_page_waits_for_the_answer_about_the_changes() {
        let mut app = App {
            pages_of: None,
            modules: vec![Box::new(gen6_home::Home::default()), Box::new(Changed { changed: true, fails: true, ..Default::default() })],
            current: 1,
            session: Session::restore(),
            frames: 20,
            warmed: 0,
            side_bar_focus: true,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();
        app.go_to(&ctx, 0);
        assert_eq!((app.current, app.pending_page), (1, Some(0)), "the page stays and the question waits");
        assert_eq!(app.unsaved_pages(), ["Changed"]);
        app.discard(1);
        assert!(app.unsaved_pages().is_empty(), "Don't save forgets the change");
        app.pending_page = None;
        app.go_to(&ctx, 0);
        assert_eq!((app.current, app.pending_page), (0, None), "a page without changes lets the other page open at once");
    }

    /// Ctrl+K opens the list of the pages, a part of a name narrows it, and Enter opens the page.
    #[test]
    fn the_keys_go_to_any_page() {
        let mut app = App {
            pages_of: None,
            modules: vec![Box::new(gen6_home::Home::default()), Box::new(Changed::default()), Box::new(gen6_archive::Archive::default())],
            current: 0,
            session: Session::default(),
            frames: 20,
            warmed: 0,
            side_bar_focus: true,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();
        let frame = |app: &mut App, events: Vec<egui::Event>, modifiers: egui::Modifiers| {
            let _ = ctx.run(egui::RawInput { events, modifiers, ..Default::default() }, |ctx| app.update_ctx(ctx));
        };
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let none = egui::Modifiers::NONE;
        frame(&mut app, Vec::new(), none);
        frame(&mut app, vec![key(egui::Key::K, egui::Modifiers::COMMAND)], egui::Modifiers::COMMAND);
        frame(&mut app, Vec::new(), none);
        assert!(app.jump.is_some());
        frame(&mut app, vec![egui::Event::Text("arch".into())], none);
        assert_eq!(app.current, 0, "typing does not move in the side bar");
        frame(&mut app, vec![key(egui::Key::Enter, none)], none);
        assert_eq!((app.current, app.jump.is_some(), app.side_bar_focus), (2, false, false));
        // Escape closes the list and stays on the page.
        frame(&mut app, vec![key(egui::Key::K, egui::Modifiers::COMMAND)], egui::Modifiers::COMMAND);
        frame(&mut app, vec![key(egui::Key::Escape, none)], none);
        assert_eq!((app.current, app.jump.is_some()), (2, false));
    }

    #[test]
    fn the_logo_is_the_icon_of_the_window() {
        let icon = window_icon().expect("the logo is a PNG picture");
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }

    #[test]
    fn clicking_in_species_page() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 2,
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };

        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });

        for x in [250.0, 300.0, 400.0, 500.0, 600.0] {
            for y in [50.0, 100.0, 150.0, 200.0, 300.0, 400.0] {
                let mut input = egui::RawInput::default();
                input.events.push(egui::Event::PointerButton {
                    pos: egui::pos2(x, y),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
                let _ = ctx.run(input, |ctx| {
                    app.update_ctx(ctx);
                });
            }
        }
    }

    #[test]
    fn sidebar_wraps_around_up_and_down() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 0,
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: true,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };

        let ctx = egui::Context::default();

        // 1. ArrowUp on Home (0) wraps to Type (7)
        let mut up_input = egui::RawInput::default();
        up_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(up_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert_eq!(app.current, 7);

        // 2. ArrowDown on Type (7) wraps to Home (0)
        let mut down_input = egui::RawInput::default();
        down_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(down_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert_eq!(app.current, 0);
    }

    #[test]
    fn entering_home_page_with_arrow_right_focuses_browse_button() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 0,
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: true,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };

        let ctx = egui::Context::default();

        // Frame 1: render Home so buttons register
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });
        assert!(app.side_bar_focus);

        // Frame 2: press ArrowRight to enter page
        let mut right_input = egui::RawInput::default();
        right_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(right_input, |ctx| {
            app.update_ctx(ctx);
        });

        assert!(!app.side_bar_focus);
        assert!(app.session.focus_page);
        let active = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert!(active.is_some());

        // Frame 3: normal idle frame
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });
        assert!(!app.side_bar_focus);
        assert!(app.session.focus_page);
        let active3 = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert_eq!(active, active3);
    }

    #[test]
    fn arrow_down_navigates_between_home_buttons() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 0,
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();

        // Frame 1: register widgets into next
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });
        // Frame 2: transfer widgets to cur and set initial active widget
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });
        let first_active = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert!(first_active.is_some());

        // Frame 3: press ArrowDown to navigate to the "Use this folder" button
        let mut down_input = egui::RawInput::default();
        down_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(down_input, |ctx| {
            app.update_ctx(ctx);
        });
        let second_active = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert!(second_active.is_some());
        assert_ne!(first_active, second_active);
    }

    #[test]
    fn archive_missing_card_has_focusable_go_to_home_button() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 1, // Archive module
            session: Session::default(), // No dump loaded -> missing
            frames: 10,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };
        let ctx = egui::Context::default();

        // Frame 1: render archive page with missing_card
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });

        // Frame 2: verify active widget is set on the "Go to Home" button
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });
        let active = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert!(active.is_some());

        // Pressing Enter activates "Go to Home" and switches module to Home (0)
        let mut enter_input = egui::RawInput::default();
        enter_input.events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(enter_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert_eq!(app.current, 0);
    }

    #[test]
    fn exiting_species_page_with_arrow_left_returns_to_sidebar() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 2,
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };

        let ctx = egui::Context::default();

        // Frame 1: render species page so widgets are registered
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });
        assert!(!app.side_bar_focus);

        // Frame 2: press ArrowLeft
        let mut left_input = egui::RawInput::default();
        left_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(left_input, |ctx| {
            app.update_ctx(ctx);
        });

        assert!(app.side_bar_focus);
        assert!(!app.session.focus_page);
    }

    #[test]
    fn sidebar_navigates_with_ctrl_arrows_and_enters_page() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 0,
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: true,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };

        let ctx = egui::Context::default();

        // 1. Ctrl + ArrowDown moves from 0 (Home) to 1 (Archive)
        let mut down_input = egui::RawInput::default();
        down_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(down_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert_eq!(app.current, 1);
        assert!(app.side_bar_focus);

        // 2. Ctrl + ArrowUp moves from 1 (Archive) to 0 (Home)
        let mut up_input = egui::RawInput::default();
        up_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(up_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert_eq!(app.current, 0);
        assert!(app.side_bar_focus);

        // 3. Ctrl + ArrowRight enters the page
        let mut enter_input = egui::RawInput::default();
        enter_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(enter_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert!(!app.side_bar_focus);
        assert!(app.session.focus_page);
    }

    #[test]
    fn ctrl_arrow_navigates_between_species_tabs() {
        let mut app = App {
            pages_of: None,
            modules: vec![
                Box::new(gen6_home::Home::default()),
                Box::new(gen6_archive::Archive::default()),
                Box::new(gen6_species::Species::default()),
                Box::new(gen6_leveling_rate::LevelingRate::default()),
                Box::new(gen6_item::Item::default()),
                Box::new(gen6_move::Move::default()),
                Box::new(gen6_ability::Ability::default()),
                Box::new(gen6_type::Type::default()),
            ],
            current: 2, // Species module
            session: Session::restore(),
            frames: 10,
            warmed: 0,
            side_bar_focus: false,
            confirm_close: false,
            pending_page: None,
            trail: Default::default(),
            saving: Default::default(),
            remembered: String::new(),
            in_sight: None,
            jump: None,
        };

        let ctx = egui::Context::default();

        // Frame 1: initial render to register tab widgets
        let _ = ctx.run(Default::default(), |ctx| {
            app.update_ctx(ctx);
        });

        // Frame 2: transfer widgets and set active to tab 0 ("General")
        let tab0_id = egui::Id::new("species_tab_0");
        let tab1_id = egui::Id::new("species_tab_1");
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), tab0_id));
            app.update_ctx(ctx);
        });

        // Frame 3: press Ctrl + ArrowRight to move to tab 1 ("Learnset")
        let mut right_input = egui::RawInput::default();
        right_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(right_input, |ctx| {
            app.update_ctx(ctx);
        });
        let active = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert_eq!(active, Some(tab1_id));

        // Frame 4: press Ctrl + ArrowLeft to move back to tab 0 ("General")
        let mut left_input = egui::RawInput::default();
        left_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(left_input, |ctx| {
            app.update_ctx(ctx);
        });
        let active_back = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        assert_eq!(active_back, Some(tab0_id));

        // Frame 5: press Ctrl + ArrowLeft from leftmost tab 0 returns to sidebar
        let mut left_sidebar_input = egui::RawInput::default();
        left_sidebar_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(left_sidebar_input, |ctx| {
            app.update_ctx(ctx);
        });
        assert!(app.side_bar_focus);
        assert!(!app.session.focus_page);
    }
}

#[cfg(test)]
mod side_bar_test {
    use super::*;

    /// Each section starts at the page that it names.
    #[test]
    fn the_sections_start_at_their_first_page() {
        let pages = App::pages();
        let first: Vec<&str> = sections().iter().map(|(place, _)| pages[*place].title()).collect();
        assert_eq!(first, ["Save", "Species", "World", "Choreography", "Font"]);
        assert_eq!(pages[0].title(), "Home");
        let section = |title: &str| section_of(pages.iter().position(|page| page.title() == title).expect(title));
        assert_eq!((section("Formula"), section("World"), section("Map Properties")), ("Database", "Overworld", "Overworld"));
        assert_eq!((section("Battle Weather"), section("Overworld Weather")), ("Battle", "Overworld"));
    }
}
