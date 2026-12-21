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

//! The Pokémon-Amie page: the Poké Puffs, the decorations and the backgrounds of the room.
//!
//! The game keeps this data in two archives that the page reads from the romfs:
//! - the Poké Puffs (the archive 223, one file): 27 records of 8 bytes, the first one is for "no Poké Puff". A record has the fullness that the
//!   Poké Puff gives, the friendship, the crowd rate (how many visiting Pokémon it calls), the number of uses and the excitement (a 32-bit
//!   number);
//! - the decorations and the backgrounds (the archive 222, two files): 172 records of 4 bytes for the decorations and 34 for the backgrounds. A
//!   record has the level of Pokémon-Amie that unlocks it and its type.
//!
//! The files that changed go on the SD card with the bytes of the files of the archives, in `amie/cake/0.bin`, `amie/goods/0.bin` and
//! `amie/goods/1.bin`. The names of the Poké Puffs are the lines 0 to 25 of the file of texts 81, in the eight languages.

mod picture;

use picture::{Pictures, BACKGROUND_ARCHIVE, BACKGROUND_FOLDER, PUFF_ARCHIVE, PUFF_FOLDER};
use sango_core::{Dump, Garc, SdCard};
use sango_ui::picture_box::{Choice, PictureBox};
use sango_ui::picker::{picker, Group};
use sango_ui::text_lines::TextLines;
use sango_ui::theme::color;
use sango_ui::{egui, widget, Module, Session};

pub const CAKE_PATH: &str = "amie/cake/0.bin";
pub const GOODS_PATH: &str = "amie/goods/0.bin";
pub const BACKGROUND_PATH: &str = "amie/goods/1.bin";

const CAKE_ARCHIVE: usize = 223;
const GOODS_ARCHIVE: usize = 222;
const CAKES: usize = 27;
const GOODS: usize = 172;
const BACKGROUNDS: usize = 34;
/// The file of texts with the names of the Poké Puffs (the line is the number of the Poké Puff minus 1).
const NAME_FILE: usize = 81;
const ENGLISH: usize = 2;
const THEMES: [&str; 34] = [
    "Normal", "Fire", "Water", "Electric", "Grass", "Ice", "Fighting", "Poison", "Ground", "Flying", "Psychic", "Bug", "Rock", "Ghost", "Dragon", "Dark", "Steel", "Fairy", "Plain pink", "Plain blue", "Plain orange",
    "Plain green", "Plain purple", "Plain brown", "Plain yellow", "Plain white", "Plain black", "Cloud pink", "Cloud blue", "Cloud orange", "Pop 1", "Pop 2", "Check", "Simple",
];
const GOOD_TYPES: [&str; 6] = ["Cushion 1A", "Cushion 1B", "Cushion 2A", "Cushion 2B", "Item 1", "Item 2"];

/// One Poké Puff.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cake {
    pub fullness: u8,
    pub friendship: u8,
    pub crowd: u8,
    pub uses: u8,
    pub excitement: u32,
}

/// A decoration or a background: the level that unlocks it and its type.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Good {
    pub level: u16,
    pub kind: u16,
}

/// All the data of the page.
#[derive(Clone, PartialEq, Debug)]
pub struct Data {
    pub cakes: Vec<Cake>,
    pub goods: Vec<Good>,
    pub backgrounds: Vec<Good>,
}

pub fn cakes_from(bytes: &[u8]) -> Option<Vec<Cake>> {
    (bytes.len() == CAKES * 8).then(|| {
        bytes.chunks_exact(8).map(|c| Cake { fullness: c[0], friendship: c[1], crowd: c[2], uses: c[3], excitement: u32::from_le_bytes([c[4], c[5], c[6], c[7]]) }).collect()
    })
}

pub fn cakes_bytes(cakes: &[Cake]) -> Vec<u8> {
    cakes.iter().flat_map(|c| [c.fullness, c.friendship, c.crowd, c.uses].into_iter().chain(c.excitement.to_le_bytes())).collect()
}

pub fn goods_from(bytes: &[u8], count: usize) -> Option<Vec<Good>> {
    (bytes.len() == count * 4).then(|| bytes.chunks_exact(4).map(|c| Good { level: u16::from_le_bytes([c[0], c[1]]), kind: u16::from_le_bytes([c[2], c[3]]) }).collect())
}

pub fn goods_bytes(goods: &[Good]) -> Vec<u8> {
    goods.iter().flat_map(|g| g.level.to_le_bytes().into_iter().chain(g.kind.to_le_bytes())).collect()
}

impl Data {
    /// Reads the three files of the romfs.
    pub fn from_dump(dump: &Dump) -> Result<Data, String> {
        let file = |archive: usize, number: usize| -> Result<Vec<u8>, String> {
            let garc = Garc::open(&dump.archive(archive))?;
            garc.first_file(number).map(<[u8]>::to_vec).ok_or_else(|| format!("The archive {archive} has no file {number}."))
        };
        Ok(Data {
            cakes: cakes_from(&file(CAKE_ARCHIVE, 0)?).ok_or("The file of the Poké Puffs has not the size that the page knows.")?,
            goods: goods_from(&file(GOODS_ARCHIVE, 0)?, GOODS).ok_or("The file of the decorations has not the size that the page knows.")?,
            backgrounds: goods_from(&file(GOODS_ARCHIVE, 1)?, BACKGROUNDS).ok_or("The file of the backgrounds has not the size that the page knows.")?,
        })
    }

    /// The data of the SD card over the data of the game: a file that is not there or not right is the one of the game.
    pub fn from_card(game: &Data, sd: &SdCard) -> Data {
        Data {
            cakes: sd.read(CAKE_PATH).and_then(|b| cakes_from(&b)).unwrap_or_else(|| game.cakes.clone()),
            goods: sd.read(GOODS_PATH).and_then(|b| goods_from(&b, GOODS)).unwrap_or_else(|| game.goods.clone()),
            backgrounds: sd.read(BACKGROUND_PATH).and_then(|b| goods_from(&b, BACKGROUNDS)).unwrap_or_else(|| game.backgrounds.clone()),
        }
    }

    /// Writes the files that differ from the game, and removes the ones that are as in the game.
    pub fn write(&self, game: &Data, sd: &SdCard) -> Result<(), String> {
        let one = |path: &str, now: Vec<u8>, was: Vec<u8>| -> Result<(), String> {
            if now == was { sd.remove(path).map(|_| ()) } else { sd.write(path, &now).map(|_| ()) }.and_then(|()| sd.mark_changed(path))
        };
        one(CAKE_PATH, cakes_bytes(&self.cakes), cakes_bytes(&game.cakes))?;
        one(GOODS_PATH, goods_bytes(&self.goods), goods_bytes(&game.goods))?;
        one(BACKGROUND_PATH, goods_bytes(&self.backgrounds), goods_bytes(&game.backgrounds))
    }

    /// The text of the CSV file of the Poké Puffs.
    pub fn cakes_text(&self) -> String {
        let mut out = String::from("number,fullness,friendship,crowd,uses,excitement\n");
        for (i, c) in self.cakes.iter().enumerate().skip(1) {
            out += &format!("{i},{},{},{},{},{}\n", c.fullness, c.friendship, c.crowd, c.uses, c.excitement);
        }
        out
    }

    /// Puts the lines of a CSV file of the Poké Puffs over the Poké Puffs. A line that is not right is left out. Gives how many were read.
    pub fn read_cakes(&mut self, text: &str) -> usize {
        let mut read = 0;
        for line in text.lines().skip(1) {
            let n: Vec<u64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 6 && (1..CAKES as u64).contains(&n[0]) && n[1..5].iter().all(|v| *v <= 255) && n[5] <= u64::from(u32::MAX) {
                self.cakes[n[0] as usize] = Cake { fullness: n[1] as u8, friendship: n[2] as u8, crowd: n[3] as u8, uses: n[4] as u8, excitement: n[5] as u32 };
                read += 1;
            }
        }
        read
    }

    /// The text of a CSV file of decorations or backgrounds.
    pub fn goods_text(list: &[Good]) -> String {
        let mut out = String::from("number,level,type\n");
        for (i, g) in list.iter().enumerate() {
            out += &format!("{},{},{}\n", i + 1, g.level, g.kind);
        }
        out
    }

    /// Puts the lines of a CSV file over a list of decorations or backgrounds. Gives how many lines were read.
    pub fn read_goods(list: &mut [Good], text: &str) -> usize {
        let mut read = 0;
        for line in text.lines().skip(1) {
            let n: Vec<u64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 3 && (1..=list.len() as u64).contains(&n[0]) && n[1] <= 65535 && n[2] <= 65535 {
                list[n[0] as usize - 1] = Good { level: n[1] as u16, kind: n[2] as u16 };
                read += 1;
            }
        }
        read
    }
}

/// The page.
pub struct AmiePage {
    tab: usize,
    selected: [u16; 3],
    data: Option<Data>,
    game: Option<Data>,
    saved: Option<Data>,
    texts: TextLines,
    pictures: Pictures,
    background_pictures: Pictures,
    background_box: PictureBox,
    background_editor: Option<(usize, sango_ui::pixel_editor::PixelEditor)>,
    background_image: usize,
    picture_box: PictureBox,
    pixel_editor: Option<(usize, sango_ui::pixel_editor::PixelEditor)>,
    loaded_for: Option<std::path::PathBuf>,
    history: sango_ui::history::History<Option<Data>>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for AmiePage {
    fn default() -> Self {
        AmiePage { tab: 0, selected: [1, 0, 0], data: None, game: None, saved: None, texts: TextLines::default(), pictures: Pictures::new(PUFF_ARCHIVE, PUFF_FOLDER), background_pictures: Pictures::new(BACKGROUND_ARCHIVE, BACKGROUND_FOLDER), background_box: PictureBox::default(), background_editor: None, background_image: 0, picture_box: PictureBox::default(), pixel_editor: None, loaded_for: None, history: Default::default(), history_key: 0, status: None }
    }
}

impl AmiePage {
    fn changed(&self) -> bool {
        self.data != self.saved || self.texts.changed() || self.pictures.changed() || self.background_pictures.changed()
    }

    fn save(&mut self, sd: &SdCard) {
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        let result = data.write(game, sd).and_then(|()| self.texts.save(sd)).and_then(|()| self.pictures.save(sd)).and_then(|()| self.background_pictures.save(sd));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.data.clone();
                (true, "Saved. The game reads Pokémon-Amie when it starts.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        let Some(data) = &self.data else { return };
        let (name, text) = match self.tab {
            0 => ("amie_poke_puffs.csv", data.cakes_text()),
            1 => ("amie_decorations.csv", Data::goods_text(&data.goods)),
            _ => ("amie_backgrounds.csv", Data::goods_text(&data.backgrounds)),
        };
        if let Some(path) = sango_ui::dialog::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match std::fs::write(&path, text) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self) {
        let Some(path) = sango_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        let tab = self.tab;
        let Some(data) = &mut self.data else { return };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let read = match tab {
                    0 => data.read_cakes(&text),
                    1 => Data::read_goods(&mut data.goods, &text),
                    _ => Data::read_goods(&mut data.backgrounds, &text),
                };
                self.status = Some((read > 0, format!("{read} lines were read.")));
            }
            Err(error) => self.status = Some((false, error.to_string())),
        }
    }

    fn puff_name(&mut self, sd: Option<&SdCard>, number: usize) -> String {
        self.texts.text(sd, ENGLISH, NAME_FILE, number - 1).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Poké Puff {number}"))
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = self.data != self.game;
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.export {
                    self.export();
                }
                if clicks.import {
                    self.import();
                }
                if clicks.reset {
                    self.data = self.game.clone();
                    self.status = Some((true, "The data of the game are back.".to_string()));
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Data of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    fn puffs_ui(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let number = usize::from(self.selected[0]).clamp(1, CAKES - 1);
        let entries: Vec<(u16, String)> = (1..CAKES).map(|n| (n as u16, sango_ui::picker::numbered(n, CAKES, &self.puff_name(sd, n)))).collect();
        let shown = entries[number - 1].1.clone();
        let (Some(data), Some(game)) = (&mut self.data, &self.game) else { return };
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Poké Puff"));
            ui.horizontal(|ui| {
                picker(ui, "amie_puff_menu", &shown, 370.0, &mut self.selected[0], None, || vec![Group { title: "Poké Puffs".to_string(), entries: entries.clone() }]);
            });
        });
        let was = game.cakes[number];
        let cake = &mut data.cakes[number];
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("What it does"));
            egui::Grid::new("amie_puff_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, name: &str, same: bool| -> bool { ui.horizontal(|ui| widget::field_name(ui, name, !same).1).inner };
                let byte = |ui: &mut egui::Ui, name: &str, help: &str, value: &mut u8, game: u8| {
                    if row(ui, name, *value == game) {
                        *value = game;
                    }
                    let mut v = i32::from(*value);
                    if widget::spin(ui, &mut v, 0.0, 255.0) {
                        *value = v as u8;
                    }
                    widget::help(ui, help);
                    ui.end_row();
                };
                byte(ui, "Friendship", "The affection that the Pokémon get each time they eat it.", &mut cake.friendship, was.friendship);
                byte(ui, "Crowd", "Added to the chance (in percent, 100 at most) that visitors start to talk. Only when this puff is the welcome snack.", &mut cake.crowd, was.crowd);
                byte(ui, "Uses", "How many portions the puff has before it is gone.", &mut cake.uses, was.uses);
                if row(ui, "Excitement", cake.excitement == was.excitement) {
                    cake.excitement = was.excitement;
                }
                ui.add(egui::DragValue::new(&mut cake.excitement).range(0..=u32::MAX).speed(1.0));
                widget::help(ui, "Added to the excitement of the talk with the visitors, up to the limit of the game. Only when this puff is the welcome snack.");
                ui.end_row();
            });
        });
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.horizontal(|ui| {
                ui.label(widget::title("Name"));
                sango_ui::language::menu(ui, "amie_text_language", &mut self.texts.language, None);
            });
            self.texts.edit(ui, sd, NAME_FILE, number - 1, 1);
        });
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Icon"));
            let file = number - 1;
            let picture = self.pictures.rgba(file);
            let key = format!("puff_{file}_{}", self.pictures.generation);
            let size = picture.as_ref().map_or((1, 1), |p| (p.0, p.1));
            let choice = self.picture_box.show(ui, &key, &format!("poke_puff_{number}.png"), picture.as_ref().map(|p| p.2.as_slice()), size, 2.0, self.pictures.differs(file));
            match choice {
                Some(Choice::Import(pixels)) => {
                    if let Err(error) = self.pictures.import(file, &pixels) {
                        self.status = Some((false, error));
                    }
                }
                Some(Choice::Edit) => {
                    if let (Some(p), None) = (&picture, &self.pixel_editor) {
                        self.pixel_editor = Some((file, sango_ui::pixel_editor::PixelEditor::new("Edit the icon", p.0, p.1, &p.2)));
                    }
                }
                Some(Choice::Reset) => self.pictures.reset(file),
                None => {}
            }
        });
    }

    fn goods_ui(&mut self, ui: &mut egui::Ui, background: bool) {
        let tab = self.tab;
        let (Some(data), Some(game)) = (&mut self.data, &self.game) else { return };
        let (list, was_list) = if background { (&mut data.backgrounds, &game.backgrounds) } else { (&mut data.goods, &game.goods) };
        let place = usize::from(self.selected[tab]).min(list.len() - 1);
        let label = |i: usize, g: &Good, was: &Good| {
            let star = if g != was { "  *" } else { "" };
            if background {
                sango_ui::picker::numbered(i + 1, list.len(), &format!("{} (level {}){star}", THEMES[i.min(THEMES.len() - 1)], g.level))
            } else {
                let kind = GOOD_TYPES.get(usize::from(g.kind)).map(|s| s.to_string()).unwrap_or_else(|| format!("type {}", g.kind));
                sango_ui::picker::numbered(i + 1, list.len(), &format!("{} - {kind} (level {}){star}", THEMES[Self::decoration_theme(i).0.min(THEMES.len() - 1)], g.level))
            }
        };
        let shown = label(place, &list[place], &was_list[place]);
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title(if background { "Background" } else { "Decoration" }));
            ui.horizontal(|ui| {
                let mut groups: std::collections::BTreeMap<u16, Vec<(u16, String)>> = Default::default();
                for (i, g) in list.iter().enumerate() {
                    groups.entry(g.level).or_default().push((i as u16, label(i, g, &was_list[i])));
                }
                picker(ui, "amie_goods_menu", &shown, 370.0, &mut self.selected[tab], None, || groups.iter().map(|(level, entries)| Group { title: format!("Level {level}"), entries: entries.clone() }).collect());
                widget::help(ui, "A star marks one that is not the one of the game.");
            });
        });
        let place = usize::from(self.selected[tab]).min(list.len() - 1);
        let was = was_list[place];
        let good = &mut list[place];
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Gift"));
            egui::Grid::new("amie_goods_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if widget::field_name(ui, "Level", good.level != was.level).1 {
                        good.level = was.level;
                    }
                    widget::help(ui, "The gift level. When visitors give a gift, the game draws it among the things that have the level of the talk.");
                });
                let mut level = i32::from(good.level);
                if widget::spin(ui, &mut level, 0.0, 99.0) {
                    good.level = level as u16;
                }
                ui.end_row();
                if !background {
                ui.horizontal(|ui| {
                    if widget::field_name(ui, "Type", good.kind != was.kind).1 {
                        good.kind = was.kind;
                    }
                    widget::help(ui, "Where the decoration can go in the room: cushion kinds go on cushion places, item kinds on item places. Each cushion in the room adds 10 to the chance that visitors come (30 at most).");
                });
                {
                    let names: Vec<String> = GOOD_TYPES.iter().map(|s| s.to_string()).collect();
                    let shown = names.get(usize::from(good.kind)).cloned().unwrap_or_else(|| good.kind.to_string());
                    let combo = sango_ui::menu::ComboBox::from_id_salt("amie_good_type").width(200.0).selected_text(shown).show_ui(ui, |ui| {
                        for (at, name) in names.iter().enumerate() {
                            sango_ui::widget::menu_value(ui, &mut good.kind, at as u16, name);
                        }
                    });
                    let values: Vec<u16> = (0..names.len() as u16).collect();
                    sango_ui::focus::combo_arrows(ui, &combo.response, &mut good.kind, &values);
                }
                ui.end_row();
                }
            });
        });
        if background {
            self.background_icons_ui(ui, &["Icon", "Wallpaper"], vec![Self::theme_start(place), Self::theme_start(place) + 1]);
        } else {
            self.background_icons_ui(ui, &["Icon"], vec![Self::decoration_file(place)]);
        }
    }

    /// The theme of a decoration or of a background: the archive 145 has the pictures of each theme one after the other. A theme has the icon
    /// and the wallpaper of its background, then the pictures of its decorations (6 for each of the 18 first themes, 4 for each of the others).
    fn theme_start(theme: usize) -> usize {
        if theme < 18 { theme * 8 } else { 18 * 8 + 1 + (theme - 18) * 6 }
    }

    /// The theme and the place in the theme of a decoration (the decorations are in the order of the themes).
    fn decoration_theme(decoration: usize) -> (usize, usize) {
        if decoration < 108 { (decoration / 6, decoration % 6) } else { (18 + (decoration - 108) / 4, (decoration - 108) % 4) }
    }

    /// The file of the picture of a decoration in the archive 145.
    fn decoration_file(decoration: usize) -> usize {
        let (theme, at) = Self::decoration_theme(decoration);
        Self::theme_start(theme) + 2 + at
    }

    /// The icon and the wallpaper of a background are the first two files of its theme.
    fn background_icons_ui(&mut self, ui: &mut egui::Ui, names: &[&str], files: Vec<usize>) {
        if files.iter().any(|f| *f >= self.background_pictures.count()) {
            return;
        }
        self.background_image = self.background_image.min(files.len() - 1);
        let label = |pictures: &Pictures, at: usize| match pictures.rgba(files[at]) {
            Some((w, h, _)) => format!("{} ({w} × {h})", names[at]),
            None => names[at].to_string(),
        };
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Icon"));
            if files.len() > 1 {
                let shown = label(&self.background_pictures, self.background_image);
                let combo = sango_ui::menu::ComboBox::from_id_salt("amie_background_image").width(220.0).selected_text(shown).show_ui(ui, |ui| {
                    for at in 0..files.len() {
                        let text = label(&self.background_pictures, at);
                        sango_ui::widget::menu_value(ui, &mut self.background_image, at, &text);
                    }
                });
                let values: Vec<usize> = (0..files.len()).collect();
                sango_ui::focus::combo_arrows(ui, &combo.response, &mut self.background_image, &values);
            }
            let file = files[self.background_image];
            let picture = self.background_pictures.rgba(file);
            let key = format!("background_{file}_{}", self.background_pictures.generation);
            let size = picture.as_ref().map_or((1, 1), |p| (p.0, p.1));
            let scale = if size.0 > 100 { 1.0 } else { 2.0 };
            let choice = self.background_box.show(ui, &key, &format!("amie_picture_{file}.png"), picture.as_ref().map(|p| p.2.as_slice()), size, scale, self.background_pictures.differs(file));
            match choice {
                Some(Choice::Import(pixels)) => {
                    if let Err(error) = self.background_pictures.import(file, &pixels) {
                        self.status = Some((false, error));
                    }
                }
                Some(Choice::Edit) => {
                    if let (Some(p), None) = (&picture, &self.background_editor) {
                        self.background_editor = Some((file, sango_ui::pixel_editor::PixelEditor::new("Edit the icon", p.0, p.1, &p.2)));
                    }
                }
                Some(Choice::Reset) => self.background_pictures.reset(file),
                None => {}
            }
        });
    }
}

impl Module for AmiePage {
    fn title(&self) -> &str {
        "Pokémon-Amie"
    }

    fn icon(&self) -> &str {
        "🧁"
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
        self.data = self.saved.clone();
        self.texts.reload();
        if let Some(root) = &self.loaded_for {
            if let Ok(sd) = SdCard::open(&root.to_string_lossy()) {
                self.pictures.discard(&sd);
                self.background_pictures.discard(&sd);
            }
        }
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Pokémon-Amie");
        let (Some(sd), Some(dump)) = (session.sd.clone(), session.dump.clone()) else {
            widget::missing_card(ui, "Choose the SD card and the dump on the Home page to change Pokémon-Amie.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            match Data::from_dump(&dump) {
                Ok(game) => {
                    self.data = Some(Data::from_card(&game, &sd));
                    self.saved = self.data.clone();
                    self.game = Some(game);
                    self.status = None;
                }
                Err(message) => {
                    self.data = None;
                    self.game = None;
                    self.saved = None;
                    self.status = Some((false, message));
                }
            }
            self.texts.open(&dump);
            self.pictures.open(&dump, &sd);
            self.background_pictures.open(&dump, &sd);
            self.history.clear();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        if self.data.is_none() {
            if let Some((_, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            }
            return;
        }
        self.bar(ui);
        ui.add_space(6.0);
        widget::tabs(ui, "amie_tabs", &["Poké Puffs", "Decorations", "Backgrounds"], &mut self.tab);
        ui.add_space(6.0);
        match self.tab {
            0 => self.puffs_ui(ui, Some(&sd)),
            1 => self.goods_ui(ui, false),
            _ => self.goods_ui(ui, true),
        }
        if let Some((at, mut editor)) = self.pixel_editor.take() {
            use sango_ui::pixel_editor::Outcome;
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
        if let Some((at, mut editor)) = self.background_editor.take() {
            use sango_ui::pixel_editor::Outcome;
            match editor.show(ui.ctx()) {
                Outcome::Open => self.background_editor = Some((at, editor)),
                Outcome::Cancel => {}
                Outcome::Apply(pixels) => {
                    if let Err(error) = self.background_pictures.import(at, &pixels) {
                        self.status = Some((false, error));
                    }
                }
            }
        }
        self.history.track(ui, self.history_key, &mut self.data);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn sample() -> Data {
        Data { cakes: vec![Cake::default(); CAKES], goods: vec![Good { level: 4, kind: 1 }; GOODS], backgrounds: vec![Good { level: 5, kind: 0 }; BACKGROUNDS] }
    }

    fn card() -> (std::path::PathBuf, SdCard) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("sango_amie_{}_{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        (folder, sd)
    }

    #[test]
    fn the_files_have_the_sizes_of_the_game() {
        let data = sample();
        assert_eq!(cakes_bytes(&data.cakes).len(), 216);
        assert_eq!(goods_bytes(&data.goods).len(), 688);
        assert_eq!(goods_bytes(&data.backgrounds).len(), 136);
        assert_eq!(cakes_from(&cakes_bytes(&data.cakes)).unwrap(), data.cakes);
        assert!(cakes_from(&[0; 10]).is_none());
    }

    #[test]
    fn only_the_files_that_changed_are_written() {
        let (folder, sd) = card();
        let game = sample();
        let mut now = game.clone();
        now.cakes[3].crowd = 99;
        now.write(&game, &sd).unwrap();
        assert!(sd.read(CAKE_PATH).is_some() && sd.read(GOODS_PATH).is_none() && sd.read(BACKGROUND_PATH).is_none());
        assert_eq!(Data::from_card(&game, &sd), now);
        game.write(&game, &sd).unwrap();
        assert!(sd.read(CAKE_PATH).is_none());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_csv_file_is_read_again_and_a_bad_line_is_left_out() {
        let mut data = sample();
        let text = data.cakes_text();
        let mut other = sample();
        other.cakes[2].uses = 9;
        assert_eq!(other.read_cakes(&text), 26);
        assert_eq!(other.cakes[2].uses, 0);
        assert_eq!(data.read_cakes("number,x\n1,2\n99,1,1,1,1,1\n"), 0);
        let mut goods = sample().goods;
        assert_eq!(Data::read_goods(&mut goods, "number,level,type\n2,7,3\n999,1,1\n"), 1);
        assert_eq!(goods[1], Good { level: 7, kind: 3 });
    }

    /// With the dump (SANGO_DUMP), the three files of the game have the sizes that the page knows.
    #[test]
    fn the_dump_has_the_files_that_the_page_reads() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let data = Data::from_dump(&Dump::open(&root).unwrap()).unwrap();
        assert_eq!((data.cakes.len(), data.goods.len(), data.backgrounds.len()), (CAKES, GOODS, BACKGROUNDS));
        assert_eq!(data.cakes[1], Cake { fullness: 50, friendship: 2, crowd: 70, uses: 1, excitement: 0 });
    }
}
