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

//! The Super Training page: the 26 training bags.
//!
//! A bag has a kind (the family of its picture and of its colour), an effect, a strength, a cost in points and a message that the game shows when
//! the bag worked. The strength is how many effort values the bag gives, the multiplier of a shot or of the movement, or the friendship that it
//! gives, as the effect says. The name of a bag is the line of its number in the file of texts 24, and its description is the line of its number plus
//! 18 in the file 27. Both are in the eight languages.
//!
//! The file `training/bags.csv` of the SD card has a line for each bag that changed, the others stay the ones of the game:
//! `number,kind,effect,strength,points,message` (number 1 to 26). The plugin reads the file when the game starts. The texts go on the SD card with the
//! layout of the romfs, in the folder `game_text`.

mod game;

mod picture;

use picture::BagPictures;
use gen6_core::SdCard;
use gen6_ui::picture_box::{Choice, PictureBox};
use gen6_ui::text_lines::TextLines;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

pub const PATH: &str = "training/bags.csv";

/// The file of texts with the names of the bags (the line is the number of the bag).
const NAME_FILE: usize = 24;
/// The file of texts with the descriptions (the line is 18 plus the number of the bag) and the messages of the success (the line is 69 plus the number).
const INFO_FILE: usize = 27;
const INFO_FIRST: usize = 18;
const MESSAGE_FIRST: usize = 69;
const ENGLISH: usize = 2;

const KINDS: [&str; 8] = ["HP", "Attack", "Defense", "Speed", "Double-Up", "Team Flare", "Reset", "Friendship"];
const EFFECTS: [&str; 14] = [
    "Gives HP effort values",
    "Gives Attack effort values",
    "Gives Defense effort values",
    "Gives Sp. Atk effort values",
    "Gives Sp. Def effort values",
    "Gives Speed effort values",
    "Makes the shots stronger",
    "Takes less damage",
    "Makes the Pokémon faster",
    "Makes the shots bigger",
    "Doubles the effort values that it gives",
    "Puts the Pokémon in an eager mood",
    "Sets all the effort values to 0",
    "Raises the friendship",
];
/// The most messages of the success that the game has.
const MESSAGES: usize = 14;

/// One bag.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bag {
    pub kind: u16,
    pub effect: u16,
    pub strength: f32,
    pub points: u16,
    pub message: u16,
}

/// The 26 bags.
#[derive(Clone, PartialEq, Debug)]
pub struct Bags(pub Vec<Bag>);

/// A decimal number as the file writes it: no useless zeros.
fn decimal(value: f32) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Bags {
    /// The bags of the game.
    pub fn game() -> Bags {
        Bags(game::BAGS.iter().map(|&(kind, effect, strength, points, message)| Bag { kind, effect, strength, points, message }).collect())
    }

    /// The text of the file: a line for each bag that is not the one of the game.
    pub fn text(&self) -> String {
        Bags::lines(self, Some(&Bags::game()))
    }

    /// The text of a file of all the bags, for the export.
    pub fn export(&self) -> String {
        Bags::lines(self, None)
    }

    fn lines(&self, only_not: Option<&Bags>) -> String {
        let mut out = String::from("# number,kind,effect,strength,points,message\n");
        for (i, now) in self.0.iter().enumerate() {
            if only_not.is_some_and(|game| game.0[i] == *now) {
                continue;
            }
            out += &format!("{},{},{},{},{},{}\n", i + 1, now.kind, now.effect, decimal(now.strength), now.points, now.message);
        }
        out
    }

    /// True when no bag is changed.
    pub fn is_game(&self) -> bool {
        *self == Bags::game()
    }

    /// Puts the lines of a file over the bags of the game. A line that is not understood is left out.
    pub fn read(text: Option<&str>) -> Bags {
        let mut bags = Bags::game();
        bags.put(text.unwrap_or(""));
        bags
    }

    /// Puts the lines of a text over the bags. Gives how many lines are good.
    fn put(&mut self, text: &str) -> usize {
        let mut count = 0;
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let fields: Vec<&str> = line.split(',').map(str::trim).collect();
            if fields.len() != 6 {
                continue;
            }
            let (number, kind, effect, points, message) = (fields[0].parse::<usize>(), fields[1].parse::<u16>(), fields[2].parse::<u16>(), fields[4].parse::<u16>(), fields[5].parse::<u16>());
            let strength = fields[3].parse::<f32>();
            if let (Ok(number), Ok(kind), Ok(effect), Ok(strength), Ok(points), Ok(message)) = (number, kind, effect, strength, points, message) {
                if (1..=26).contains(&number) && kind < 8 && usize::from(effect) < EFFECTS.len() && strength.is_finite() && (0.0..=1000.0).contains(&strength) && usize::from(message) < MESSAGES {
                    self.0[number - 1] = Bag { kind, effect, strength, points, message };
                    count += 1;
                }
            }
        }
        count
    }

    /// Reads the file of the SD card.
    pub fn load(sd: Option<&SdCard>) -> Bags {
        Bags::read(sd.and_then(|sd| sd.read(PATH)).and_then(|bytes| String::from_utf8(bytes).ok()).as_deref())
    }
}

/// The page.
pub struct TrainingPage {
    selected: u16,
    bags: Bags,
    saved: Bags,
    texts: TextLines,
    pictures: BagPictures,
    picture_box: PictureBox,
    pixel_editor: Option<(usize, gen6_ui::pixel_editor::PixelEditor)>,
    loaded_for: Option<std::path::PathBuf>,
    history: gen6_ui::history::History<Bags>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for TrainingPage {
    fn default() -> Self {
        TrainingPage { selected: 0, bags: Bags::game(), saved: Bags::game(), texts: TextLines::default(), pictures: BagPictures::default(), picture_box: PictureBox::default(), pixel_editor: None, loaded_for: None, history: Default::default(), history_key: 0, status: None }
    }
}

impl TrainingPage {
    fn changed(&self) -> bool {
        self.bags != self.saved || self.texts.changed() || self.pictures.changed()
    }

    fn save(&mut self, sd: &SdCard) {
        let table = if self.bags.is_game() { sd.remove(PATH).map(|_| ()) } else { sd.write(PATH, self.bags.text().as_bytes()).map(|_| ()) }.and_then(|()| sd.mark_changed(PATH));
        let result = table.and_then(|()| self.texts.save(sd)).and_then(|()| self.pictures.save(sd));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.bags.clone();
                (true, "Saved. A game that runs reads the bags again by itself.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name("training_bags.csv").add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match gen6_core::csv_text::write_file(&path, self.bags.export()) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        self.status = Some(match gen6_core::csv_text::read_file(&path).map(|text| self.bags.put(&text)) {
            Ok(0) => (false, "The file has no line of a training bag.".to_string()),
            Ok(count) => (true, format!("{count} lines were read.")),
            Err(error) => (false, error),
        });
    }

    fn name(&mut self, sd: Option<&SdCard>, index: usize) -> String {
        self.texts.text(sd, ENGLISH, NAME_FILE, index + 1).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("Bag {}", index + 1))
    }

    fn picker_ui(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let game = Bags::game();
        let entries: Vec<(u16, String)> = (0..26)
            .map(|i| {
                let star = if self.bags.0[i] != game.0[i] { "  *" } else { "" };
                (i as u16, gen6_ui::picker::numbered(i + 1, 26, &format!("{}{star}", self.name(sd, i))))
            })
            .collect();
        let shown = entries[self.selected as usize].1.clone();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Training bag"));
            ui.horizontal(|ui| {
                picker(ui, "training_menu", &shown, 370.0, &mut self.selected, None, || vec![Group { title: "Training bags".to_string(), entries: entries.clone() }]);
                widget::help(ui, "Choose a bag, with the search field. A star marks one that is not the one of the game.");
            });
        });
    }

    fn texts_card(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let number = self.selected as usize + 1;
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.horizontal(|ui| {
                ui.label(widget::title("Texts"));
                gen6_ui::language::menu(ui, "training_text_language", &mut self.texts.language, None);
            });
            ui.label(widget::hint("Name"));
            self.texts.edit(ui, sd, NAME_FILE, number, 1);
            ui.label(widget::hint("Description"));
            self.texts.edit(ui, sd, INFO_FILE, INFO_FIRST + number, 4);
        });
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Icon"));
            let picture = self.pictures.rgba(number);
            let key = format!("bag_{number}_{}", self.pictures.generation);
            let size = picture.as_ref().map_or((1, 1), |p| (p.0, p.1));
            let choice = self.picture_box.show(ui, &key, &format!("training_bag_{number}.png"), picture.as_ref().map(|p| p.2.as_slice()), size, 3.0, self.pictures.differs(number));
            match choice {
                Some(Choice::Import(pixels)) => {
                    if let Err(error) = self.pictures.import(number, &pixels) {
                        self.status = Some((false, error));
                    }
                }
                Some(Choice::Edit) => {
                    if let (Some(p), None) = (&picture, &self.pixel_editor) {
                        self.pixel_editor = Some((number, gen6_ui::pixel_editor::PixelEditor::new("Edit the icon", p.0, p.1, &p.2)));
                    }
                }
                Some(Choice::Reset) => self.pictures.reset(number),
                None => {}
            }
        });
    }

    fn fields_card(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let place = self.selected as usize;
        let was = Bags::game().0[place];
        let messages: Vec<String> = (0..MESSAGES)
            .map(|m| {
                let text = self.texts.text(sd, ENGLISH, INFO_FILE, MESSAGE_FIRST + m).unwrap_or_default().replace('\n', " ");
                format!("{m} - {}", text.chars().take(40).collect::<String>())
            })
            .collect();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("What the bag does"));
            egui::Grid::new("training_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let bag = &mut self.bags.0[place];
                let row = |ui: &mut egui::Ui, name: &str, note: &str, same: bool| -> bool {
                    ui.horizontal(|ui| {
                        let back = widget::field_name(ui, name, !same).1;
                        widget::help(ui, note);
                        back
                    })
                    .inner
                };
                if row(ui, "Kind", "The group of the bag. It chooses the encouragement messages that show while the player punches the bag (three for each kind). The Team Flare kind is never drawn as a gift.", bag.kind == was.kind) {
                    bag.kind = was.kind;
                }
                list_menu(ui, "training_kind", &mut bag.kind, &KINDS.iter().map(|s| s.to_string()).collect::<Vec<_>>(), 260.0);
                ui.end_row();
                if row(ui, "Effect", "What the bag does when the training succeeds: it adds EVs to a stat, or friendship, or it changes the shots of Super Training.", bag.effect == was.effect) {
                    bag.effect = was.effect;
                }
                list_menu(ui, "training_effect", &mut bag.effect, &EFFECTS.iter().map(|s| s.to_string()).collect::<Vec<_>>(), 260.0);
                ui.end_row();
                if row(ui, "Strength", "The number that the effect uses: the EVs or the friendship that it adds, or the factor of the EVs that a stage gives.", bag.strength == was.strength) {
                    bag.strength = was.strength;
                }
                ui.add(egui::DragValue::new(&mut bag.strength).range(0.0..=1000.0).speed(0.1).max_decimals(3)).on_hover_text("The effort values that the bag gives, the multiplier of the shots or of the movement, or the friendship that it gives, as the effect says.");
                ui.end_row();
                if row(ui, "Points used", "The training points that the Pokémon gets with the bag. One point goes away for every 5 punches.", bag.points == was.points) {
                    bag.points = was.points;
                }
                let mut points = i32::from(bag.points);
                if widget::spin(ui, &mut points, 0.0, 999.0) {
                    bag.points = points as u16;
                }
                ui.end_row();
                if row(ui, "Message", "The message that shows when the training succeeds.", bag.message == was.message) {
                    bag.message = was.message;
                }
                list_menu(ui, "training_message", &mut bag.message, &messages, 260.0);
                ui.end_row();
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = !self.bags.is_game();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.export {
                    self.export();
                }
                if clicks.import {
                    self.import();
                }
                if clicks.reset {
                    self.bags = Bags::game();
                    self.status = Some((true, "The training bags of the game are back.".to_string()));
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Bags of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }
}

/// A menu of a list of names that gives the place of the chosen one.
fn list_menu(ui: &mut egui::Ui, id: &str, value: &mut u16, names: &[String], width: f32) {
    let shown = names.get(usize::from(*value)).map_or_else(|| value.to_string(), |name| gen6_ui::picker::numbered(*value, names.len(), name));
    let combo = gen6_ui::menu::ComboBox::from_id_salt(id).width(width).selected_text(shown).show_ui(ui, |ui| {
        for (at, name) in names.iter().enumerate() {
            gen6_ui::widget::menu_value(ui, value, at as u16, &gen6_ui::picker::numbered(at, names.len(), name));
        }
    });
    let values: Vec<u16> = (0..names.len() as u16).collect();
    gen6_ui::focus::combo_arrows(ui, &combo.response, value, &values);
}

impl Module for TrainingPage {
    fn title(&self) -> &str {
        "Super Training"
    }

    fn icon(&self) -> &str {
        "🥊"
    }

    fn unsaved(&self) -> bool {
        self.changed()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.clone() {
            self.save(&sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.bags = self.saved.clone();
        self.texts.reload();
        if let Some(root) = &self.loaded_for {
            if let Ok(sd) = SdCard::open(&root.to_string_lossy()) {
                self.pictures.discard(&sd);
            }
        }
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Super Training");
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the training bags.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            self.bags = Bags::load(Some(&sd));
            self.saved = self.bags.clone();
            self.history.clear();
            if let Some(dump) = session.dump.clone() {
                self.texts.open(&dump);
                self.pictures.open(&dump, &sd);
            }
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        self.bar(ui);
        ui.add_space(6.0);
        self.picker_ui(ui, Some(&sd));
        self.fields_card(ui, Some(&sd));
        self.texts_card(ui, Some(&sd));
        if let Some((at, mut editor)) = self.pixel_editor.take() {
            use gen6_ui::pixel_editor::Outcome;
            match editor.show(ui.ctx()) {
                Outcome::Open => self.pixel_editor = Some((at, editor)),
                Outcome::Cancel => {}
                Outcome::Apply(pixels) => {
                    if let Err(error) = self.pictures.import(at, &pixels) {
                        self.status = Some((false, error));
                    }
                }
            }
        }
        self.history.track(ui, self.history_key, &mut self.bags);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card() -> (std::path::PathBuf, SdCard) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("gen6_training_{}_{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        (folder, sd)
    }

    #[test]
    fn the_bags_of_the_game_have_the_numbers_of_the_game() {
        let game = Bags::game();
        assert_eq!(game.0.len(), 26);
        assert_eq!(game.0[0], Bag { kind: 0, effect: 0, strength: 1.0, points: 2, message: 0 });
        assert_eq!(game.0[25], Bag { kind: 7, effect: 13, strength: 20.0, points: 50, message: 13 });
        assert!(game.is_game());
    }

    #[test]
    fn a_change_is_written_as_one_line_and_read_again() {
        let (folder, sd) = card();
        let mut page = TrainingPage::default();
        page.bags.0[3].strength = 2.5;
        page.bags.0[3].points = 9;
        page.save(&sd);
        assert!(!page.changed());
        let text = String::from_utf8(sd.read(PATH).unwrap()).unwrap();
        assert_eq!(text.lines().count(), 2, "the header and one line");
        assert!(text.contains("4,1,1,2.5,9,1"));
        assert_eq!(Bags::load(Some(&sd)), page.bags);
        page.bags = Bags::game();
        page.save(&sd);
        assert!(sd.read(PATH).is_none());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_line_that_is_not_valid_is_left_out() {
        assert!(Bags::read(Some("1,2,3\n99,1,1,1,1,1\n1,9,1,1,1,1\n1,1,99,1,1,1\n1,1,1,1,1,99\nnot a line\n")).is_game());
    }

    #[test]
    fn the_export_has_every_bag() {
        let text = Bags::game().export();
        assert_eq!(text.lines().count(), 27);
        assert!(Bags::read(Some(&text)).is_game());
    }

    #[test]
    fn a_frame_draws_and_the_keys_undo_a_change() {
        let (folder, sd) = card();
        let mut session = Session { sd: Some(sd), ..Session::default() };
        let mut page = TrainingPage::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut TrainingPage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        frame(&mut page, &mut session, egui::RawInput::default());
        page.bags.0[0].points = 77;
        frame(&mut page, &mut session, egui::RawInput::default());
        assert_eq!(page.bags.0[0].points, 77);
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.bags.0[0].points, Bags::game().0[0].points, "Ctrl+Z gives the points back");
        let _ = std::fs::remove_dir_all(folder);
    }
}
