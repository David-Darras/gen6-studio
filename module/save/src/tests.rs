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

//! The tests of the whole page. They need the dump (`GEN6_DUMP`). One of them also needs a save of the game (`GEN6_SAVE`); it
//! works on a copy.

use crate::context::GameData;
use crate::data::{self, Place, Trainer};
use crate::format::{self, Save};
use crate::pokemon::{self, Pokemon};
use crate::{controls, live, page, SavePage};
use gen6_core::{Dump, SdCard};
use gen6_ui::{egui, widget, Module, Session};
use std::path::PathBuf;

pub(crate) fn dump() -> Option<Dump> {
    Dump::open(&std::env::var("GEN6_DUMP").ok()?).ok()
}

/// A save with no data of the open game.
fn empty_save() -> Save {
    if gen6_core::game::Game::current().is_x_y() {
        format::empty_x_y_for_test()
    } else {
        format::empty_for_test()
    }
}

/// A folder for one test. The copies of the save and the settings go next to it, never in the folders of the user.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("gen6_save_page_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("card")).unwrap();
    std::env::set_var("GEN6_CONFIG_DIR", std::env::temp_dir().join(format!("gen6_save_config_{}", std::process::id())));
    folder
}

struct Window {
    ctx: egui::Context,
    session: Session,
    page: SavePage,
}

impl Window {
    fn new(folder: &std::path::Path, save: &[u8], dump: Dump) -> Window {
        let file = folder.join("main");
        std::fs::write(&file, save).unwrap();
        let sd = SdCard::open(&folder.join("card").to_string_lossy()).unwrap();
        let session = Session { dump: Some(dump), sd: Some(sd), save_file: Some(file), focus_page: true, ..Session::default() };
        gen6_species::menus::set_source(&session);
        Window { ctx: egui::Context::default(), session, page: SavePage::default() }
    }

    /// One frame with the input, and one more so that the page settles.
    fn frame(&mut self, input: egui::RawInput) {
        for input in [input, Default::default()] {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1600.0))), ..input };
            let (page, session) = (&mut self.page, &mut self.session);
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    page.ui(ui, session);
                });
            });
        }
    }

    fn key(&mut self, key: egui::Key) {
        self.frame(egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() });
    }

    fn focus(&mut self, id: egui::Id) {
        self.ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), id));
        self.frame(Default::default());
    }

    fn save(&self) -> &Save {
        self.page.edited.as_ref().unwrap()
    }

    /// Draws every tab, and checks that drawing changes nothing.
    fn look_at_every_tab(&mut self) {
        let before = self.save().clone();
        for tab in 0..page::TABS.len() {
            self.page.tab = tab;
            self.focus(widget::tab_id("save", tab));
            self.frame(Default::default());
            assert_eq!(self.save().changed_blocks(&before), Vec::<usize>::new(), "the tab {} changes the save by itself", page::TABS[tab]);
        }
    }
}

#[test]
fn the_keys_reach_the_tabs_and_the_places() {
    let Some(dump) = dump() else { return };
    let folder = folder("keys");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    assert!(!window.page.unsaved());
    window.focus(widget::tab_id("save", 0));
    window.key(egui::Key::ArrowRight);
    assert_eq!(window.page.tab, 1, "the arrows open the tabs");
    window.key(egui::Key::ArrowLeft);
    window.focus(controls::grid_id("party"));
    window.key(egui::Key::ArrowRight);
    window.key(egui::Key::ArrowRight);
    assert_eq!(window.page.party_slot, 2);
    window.key(egui::Key::ArrowLeft);
    assert_eq!(window.page.party_slot, 1);
    // A new Pokémon with the keys, then undone.
    window.frame(gen6_ui::history::test_keys(egui::Key::N));
    let party = data::party(window.save());
    assert_eq!(party.len(), 1);
    // The best that a new Pokémon can have: level 100, friendship and PP Ups.
    assert_eq!((party[0].species(), party[0].level(), party[0].friendship(), party[0].pp_ups(0)), (25, 100, 255, 3));
    assert!(party[0].stat(0) > 0 && party[0].hp() == party[0].stat(0) && party[0].move_id(0) != 0 && !party[0].is_shiny());
    window.frame(gen6_ui::history::test_keys(egui::Key::Z));
    assert_eq!(data::party_count(window.save()), 0, "undone");
    // In a box, down goes one row.
    window.page.tab = 4;
    window.focus(widget::tab_id("save", 4));
    window.focus(controls::grid_id("box"));
    window.key(egui::Key::ArrowDown);
    window.key(egui::Key::ArrowRight);
    assert_eq!(window.page.box_slot, 7);
    window.frame(gen6_ui::history::test_keys(egui::Key::N));
    assert_eq!(data::boxed(window.save(), 0, 7).species(), 25);
    window.look_at_every_tab();
    let _ = std::fs::remove_dir_all(folder);
}

/// The nickname has the text box of the game: the keys reach it, Enter starts to type, and the name is given.
#[test]
fn the_keys_write_a_nickname() {
    let Some(dump) = dump() else { return };
    let folder = folder("nickname");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    window.focus(controls::grid_id("party"));
    window.frame(gen6_ui::history::test_keys(egui::Key::N));
    window.frame(Default::default());
    // The test presses no other button: Import and Export of the page open a window of the system.
    let nickname = window.ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("save_nickname_box"))).expect("the box of the nickname");
    let widgets = window.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
    assert!(widgets.iter().any(|one| one.id == nickname), "the keys do not reach the box of the nickname");
    window.focus(nickname);
    // Enter starts to type.
    window.key(egui::Key::Enter);
    window.frame(Default::default());
    let select_all = egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND };
    window.frame(egui::RawInput { events: vec![select_all], modifiers: egui::Modifiers::COMMAND, ..Default::default() });
    window.frame(egui::RawInput { events: vec![egui::Event::Text("Sparky".into())], ..Default::default() });
    window.key(egui::Key::Escape);
    let given = data::party(window.save()).first().is_some_and(|p| p.nickname() == "Sparky" && p.has_nickname());
    assert!(given, "no box takes the nickname with the keys");
    let _ = std::fs::remove_dir_all(folder);
}

/// The tab Map works with the keys only: the list of the sides reaches the last diagonal.
#[test]
fn the_keys_turn_the_player_to_a_diagonal() {
    let Some(dump) = dump() else { return };
    let folder = folder("facing");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    window.page.tab = 1;
    window.frame(Default::default());
    let widgets = window.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
    let mut turned = false;
    for one in widgets {
        window.page.tab = 1;
        window.frame(Default::default());
        window.focus(one.id);
        for _ in 0..8 {
            window.key(egui::Key::ArrowDown);
        }
        window.frame(Default::default());
        turned = data::place(window.save()).facing == 7;
        if turned {
            break;
        }
    }
    assert!(turned, "no list gives the diagonals with the keys");
    let _ = std::fs::remove_dir_all(folder);
}

/// The tab Bag: with the keys, an arrow moves an item, and the keys stay on that item; the mouse drags it by its handle.
#[test]
fn an_item_of_the_bag_moves_with_the_keys_and_the_mouse() {
    let Some(dump) = dump() else { return };
    let folder = folder("bag_order");
    let mut save = empty_save();
    data::set_pocket(&mut save, 0, &[(1, 1), (2, 2), (3, 3)]);
    let mut window = Window::new(&folder, &save.to_bytes(), dump);
    window.frame(Default::default());
    window.page.tab = 3;
    window.frame(Default::default());
    let order = |window: &Window| data::pocket(window.save(), 0).iter().map(|entry| entry.0).collect::<Vec<_>>();
    let widgets = window.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
    let mut found = false;
    // Only the arrows are as small as this below the tabs: the other widgets open menus or change the whole Bag.
    for one in widgets.iter().filter(|one| one.rect.width() < 30.0 && one.rect.top() > 140.0) {
        data::set_pocket(window.page.edited.as_mut().unwrap(), 0, &[(1, 1), (2, 2), (3, 3)]);
        window.frame(Default::default());
        window.focus(one.id);
        window.key(egui::Key::Enter);
        window.frame(Default::default());
        if order(&window) == [2, 1, 3] && window.page.tab == 3 {
            // The keys are still on the arrow of the first item.
            window.key(egui::Key::Enter);
            window.frame(Default::default());
            if order(&window) == [2, 3, 1] {
                found = true;
                break;
            }
        }
    }
    assert!(found, "no arrow moves the item down with the keys");
    window.frame(Default::default());
    let handles = window.ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(egui::Id::new("save_bag_handles"))).unwrap();
    let (from, to) = (handles[2].center(), handles[0].center());
    let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for event in [egui::Event::PointerMoved(from), egui::Event::PointerMoved(from), press(from, true), egui::Event::PointerMoved(from.lerp(to, 0.5)), egui::Event::PointerMoved(to), press(to, false)] {
        window.frame(egui::RawInput { events: vec![event], ..Default::default() });
    }
    window.frame(Default::default());
    assert_eq!(order(&window), [1, 2, 3]);
    let _ = std::fs::remove_dir_all(folder);
}

/// The tab Settings works with the keys only: the list of the languages, and the options keep the kind of text.
#[test]
fn the_keys_choose_the_language() {
    let Some(dump) = dump() else { return };
    let folder = folder("language");
    let mut save = empty_save();
    let mut trainer = data::Trainer::read(&save);
    trainer.language = 3;
    trainer.write(&mut save);
    let mut window = Window::new(&folder, &save.to_bytes(), dump);
    window.frame(Default::default());
    window.page.tab = 5;
    window.frame(Default::default());
    let widgets = window.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
    let mut chosen = false;
    for one in widgets {
        window.page.tab = 5;
        window.frame(Default::default());
        // The arrows change a list and open no window.
        window.focus(one.id);
        window.key(egui::Key::ArrowDown);
        window.frame(Default::default());
        let trainer = data::Trainer::read(window.save());
        // The menu has English first, then the order of the game: the language after French is Italian.
        chosen = trainer.language == 4 && (trainer.options >> 4) & 0xF == 4;
        if chosen {
            break;
        }
    }
    assert!(chosen, "no list gives the language with the keys");
    let _ = std::fs::remove_dir_all(folder);
}

/// The tab Boxes works with the keys only: the list of the wallpapers changes the one of the box that shows.
#[test]
fn the_keys_choose_the_wallpaper_of_a_box() {
    let Some(dump) = dump() else { return };
    let folder = folder("wallpaper");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    window.page.tab = 4;
    window.page.box_number = 2;
    window.frame(Default::default());
    let widgets = window.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
    let mut chosen = false;
    for one in widgets {
        window.page.tab = 4;
        window.page.box_number = 2;
        window.frame(Default::default());
        // The arrows change a list and open no window.
        window.focus(one.id);
        window.key(egui::Key::ArrowDown);
        window.frame(Default::default());
        chosen = data::wallpaper(window.save(), 2) == 1;
        if chosen {
            break;
        }
    }
    assert!(chosen, "no list gives the wallpaper with the keys");
    assert_eq!((data::wallpaper(window.save(), 1), data::wallpaper(window.save(), 3)), (0, 0));
    let _ = std::fs::remove_dir_all(folder);
}

/// The tab Events works with the keys only: from the tabs, Ctrl and the arrows reach the check boxes, and Enter sets an event.
#[test]
fn the_keys_set_an_event() {
    let Some(dump) = dump() else { return };
    let folder = folder("events");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    window.page.tab = 2;
    window.focus(widget::tab_id("save", 2));
    let before = window.save().clone();
    let ctrl = egui::Modifiers::CTRL;
    let mut presses = 0;
    while window.save().changed_blocks(&before).is_empty() && presses < 12 {
        window.frame(egui::RawInput {
            modifiers: ctrl,
            events: vec![egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: ctrl }],
            ..Default::default()
        });
        window.key(egui::Key::Enter);
        window.key(egui::Key::Escape);
        presses += 1;
    }
    assert_eq!(window.save().changed_blocks(&before), vec![format::EVENTS], "the keys reach an event");
    let _ = std::fs::remove_dir_all(folder);
}

/// A new ability and a new nature that another page writes while the Save page is open show in its menus, and the changes of the save stay.
#[test]
fn the_names_of_the_other_pages_are_read_again() {
    let Some(dump) = dump() else { return };
    let folder = folder("names");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    let edited = window.page.edited.as_mut().unwrap();
    let mut trainer = Trainer::read(edited);
    trainer.money = 4321;
    trainer.write(edited);
    assert!(window.page.lists.abilities.get(191).is_none());
    // The file of a new ability: its id, then the name and the description in each language.
    let mut ability = b"SABR".to_vec();
    ability.extend_from_slice(&[1, 192, 0, 0]);
    for _ in 0..8 {
        for text in ["Quick Start", "Description"] {
            let units: Vec<u16> = text.encode_utf16().collect();
            ability.extend_from_slice(&(units.len() as u16).to_le_bytes());
            units.iter().for_each(|unit| ability.extend_from_slice(&unit.to_le_bytes()));
        }
    }
    window.session.sd.as_ref().unwrap().write("ability/192.bin", &ability).unwrap();
    window.frame(Default::default());
    assert_eq!(window.page.lists.abilities.get(191).map(String::as_str), Some("Quick Start"));
    assert_eq!(Trainer::read(window.save()).money, 4321, "the changes stay");
    let _ = std::fs::remove_dir_all(folder);
}

/// An item and an ability of the game that get a new name show it in the menus of the Save page.
#[test]
fn the_new_names_of_the_game_show_in_the_menus() {
    let Some(dump) = dump() else { return };
    let folder = folder("renames");
    let archive = gen6_core::Garc::open(&dump.archive(gen6_core::text::LANGUAGES[2].archive)).unwrap();
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    assert_eq!(window.page.items.lock().unwrap().rows[1].name, "Master Ball");
    // The files of the names: the items in the file 116, the abilities in the file 37.
    for (file, name) in [(116, "Two"), (37, "Smell")] {
        let mut texts = gen6_core::text::TextFile::from_bytes(archive.first_file(gen6_core::text::native(file)).unwrap()).unwrap();
        texts.set_text(1, name).unwrap();
        window.session.sd.as_ref().unwrap().write(&gen6_core::text::sd_path(2, file), &texts.to_bytes()).unwrap();
    }
    window.frame(Default::default());
    assert_eq!(window.page.items.lock().unwrap().rows[1].name, "Two");
    assert_eq!(window.page.items.lock().unwrap().rows[2].name, "Ultra Ball");
    assert_eq!(window.page.lists.abilities[0], "Smell");
    let _ = std::fs::remove_dir_all(folder);
}

/// The grids show the icon of the form of a Pokémon: Deoxys has another icon in each form.
#[test]
fn the_icon_of_a_pokemon_follows_its_form() {
    let Some(dump) = dump() else { return };
    let mut icons = gen6_species::FormIcons::default();
    icons.open(&dump);
    let ctx = egui::Context::default();
    let plain = icons.get(&ctx, None, 386, 0, false).expect("Deoxys has an icon").id();
    let attack = icons.get(&ctx, None, 386, 1, false).expect("its Attack Forme too").id();
    assert_ne!(plain, attack);
    assert!(icons.get(&ctx, None, 25, 0, false).is_some() && icons.get(&ctx, None, 3, 0, true).is_some());
}

#[test]
fn save_writes_the_file_and_asks_the_game() {
    let Some(dump) = dump() else { return };
    let folder = folder("write");
    let mut window = Window::new(&folder, &empty_save().to_bytes(), dump);
    window.frame(Default::default());
    let edited = window.page.edited.as_mut().unwrap();
    let mut trainer = Trainer::read(edited);
    trainer.money = 5000;
    trainer.write(edited);
    data::move_player(edited, Place { map: 7, x: 9.0, y: 0.0, z: 9.0, facing: 1 });
    window.frame(Default::default());
    assert!(window.page.unsaved());
    gen6_ui::Module::save_changes(&mut window.page, &egui::Context::default(), &mut window.session);
    assert!(!window.page.unsaved(), "{:?}", window.page.status);
    let written = Save::read(&folder.join("main")).unwrap();
    assert_eq!(Trainer::read(&written).money, 5000);
    assert!(data::moves_at_continue(&written));
    let changes = live::Changes::parse(&window.session.sd.as_ref().unwrap().read(live::FILE).unwrap()).unwrap();
    assert_eq!(changes.place.map(|p| p.map), Some(7));
    assert_eq!(changes.blocks.iter().map(|b| b.0).collect::<Vec<_>>(), [format::MISC]);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_maps_have_a_name_and_an_arrival_point() {
    let Some(dump) = dump() else { return };
    let data = GameData::open(&dump, None).unwrap();
    if gen6_core::game::Game::current().is_x_y() {
        assert!(data.maps.len() > 300);
        return;
    }
    assert!(data.maps.len() > 500);
    let town = data.map(224).unwrap();
    assert_eq!((town.name.as_str(), town.start.x, town.start.z, town.start.map), ("Littleroot Town", 153.0, 243.0, 224));
}

#[test]
fn a_save_of_the_game_is_read_and_written_as_it_is() {
    let (Some(dump), Ok(path)) = (dump(), std::env::var("GEN6_SAVE")) else { return };
    let bytes = std::fs::read(path).unwrap();
    let save = Save::parse(bytes.clone()).unwrap();
    assert_eq!(save.to_bytes(), bytes, "the checksums are the ones of the game");
    let trainer = Trainer::read(&save);
    println!("{trainer:?}\nparty of {}, at {:?}", data::party_count(&save), data::place(&save));
    let folder = folder("real");
    let mut window = Window::new(&folder, &bytes, dump.clone());
    let mut game = GameData::open(&dump, None).unwrap();
    // Each Pokémon of the file is encrypted again as the game did it.
    let block = save.block(format::PARTY);
    for slot in 0..data::party_count(&save) {
        let record = &block[slot * pokemon::PARTY..(slot + 1) * pokemon::PARTY];
        let found = Pokemon::read(record);
        assert!(found.sound, "the checksum of the Pokémon {slot}");
        assert_eq!(found.to_party().as_slice(), record);
        let mut again = found;
        game.calculate(&mut again);
        println!("{} lv {} {:?} {}", found.nickname(), found.level(), (0..6).map(|s| found.stat(s)).collect::<Vec<_>>(), game.species_name(found.species(), found.language()));
        assert_eq!(again.stats, found.stats, "the statistics of the Pokémon {slot}");
    }
    let boxes = save.block(format::BOXES);
    let mut filled = 0;
    for (place, record) in boxes.chunks_exact(pokemon::STORED).enumerate() {
        let found = Pokemon::read(record);
        assert!(found.sound, "the checksum of the place {place}");
        assert_eq!(found.to_stored().as_slice(), record, "the place {place}");
        filled += usize::from(!found.is_empty());
    }
    println!("{filled} Pokémon in the boxes, the first box is {:?}", data::box_name(&save, 0));
    for pocket in 0..data::POCKETS.len() {
        println!("{}: {} items", data::POCKETS[pocket].0, data::pocket(&save, pocket).len());
    }
    window.frame(Default::default());
    window.look_at_every_tab();
    assert!(!window.page.unsaved());
    let _ = std::fs::remove_dir_all(folder);
}

/// A set of Showdown text goes in a Pokémon and comes out again, and Hidden Power gets the type that the set asks for.
#[test]
fn a_showdown_set_is_applied_and_exported() {
    let Some(dump) = dump() else { return };
    let mut game = GameData::open(&dump, None).unwrap();
    let mut pokemon = crate::editor::new_pokemon(&mut game, &Trainer::read(&empty_save()), crate::editor::Origin::default(), 25);
    let text = "Garchomp (F) @ Choice Band\nAbility: Rough Skin\nLevel: 50\nEVs: 252 Atk / 252 Spe\nJolly Nature\nIVs: 30 SpA\n- Earthquake\n- Outrage\n- Hidden Power Fire\n";
    let problems = crate::sets::import(&mut game, &mut pokemon, text).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!((pokemon.species(), pokemon.gender(), pokemon.level(), pokemon.ev(1), pokemon.ev(5)), (445, 1, 50, 252, 252));
    assert_eq!(crate::sets::hidden_power_type(&pokemon), 8, "Fire");
    let back = crate::sets::export(&game, &pokemon);
    assert!(back.contains("Garchomp") && back.contains("Choice Band") && back.contains("Jolly Nature") && back.contains("Level: 50"), "{back}");
}

/// Every species and form replaces the boxes once, at level 50 and not shiny. A bank keeps its boxes in its file.
#[test]
fn the_outfit_of_a_save_is_read_and_written() {
    use crate::fashion::{self, Values};
    for boy in [false, true] {
        let fields = fashion::fields(boy);
        // No two fields share a bit, and each value fits.
        let mut used = 0u128;
        for field in fields {
            let mask = ((1u128 << field.width) - 1) << field.bit;
            assert_eq!(used & mask, 0, "{}", field.name);
            used |= mask;
            let largest = match field.values {
                Values::Piece(_, count) => usize::from(count),
                Values::Color(colors) => colors.len() - 1,
                Values::Choice(choices) => choices.len(),
            };
            assert!(largest < 1 << field.width, "{}", field.name);
        }
        assert!(fashion::is_of(&fashion::first_outfit(boy), boy));
        assert!(!fashion::is_of(&fashion::first_outfit(boy), !boy));
    }
    // A real save of X or Y has an outfit that the fields can read.
    let Ok(path) = std::env::var("GEN6_XY_SAVE") else { return };
    let save = Save::read(std::path::Path::new(&path)).unwrap();
    let boy = save.block(crate::format::TRAINER)[crate::data::GENDER_AT] == 0;
    let outfit = fashion::outfit(&save);
    assert!(fashion::is_of(outfit, boy), "{outfit:?}");
    for field in fashion::fields(boy) {
        let value = fashion::get(outfit, field.bit, field.width);
        let count = match field.values {
            Values::Piece(_, count) => usize::from(count) + 1,
            Values::Color(colors) => colors.len(),
            Values::Choice(choices) => choices.len() + 1,
        };
        println!("{}: {value}", field.name);
        assert!(value < count, "{}: {value}", field.name);
    }
    if let Ok(dump) = std::env::var("GEN6_DUMP") {
        let names = fashion::Names::read(&gen6_core::Dump::open(&dump).unwrap());
        assert!(names.len() > 250, "{}", names.len());
        for field in fashion::fields(boy) {
            if let Values::Piece(first, _) = field.values {
                let value = fashion::get(outfit, field.bit, field.width);
                if value > 0 {
                    println!("{}: {}", field.name, names.piece(boy, field, first + value as u16 - 1, value - 1));
                }
            }
        }
    }
}

#[test]
fn every_pokemon_replaces_the_boxes_and_a_bank_keeps_them() {
    let Some(dump) = dump() else { return };
    // GEN6_SD: a copy of an SD card with packs.
    let sd = std::env::var("GEN6_SD").ok().map(|path| SdCard::open_with(&path, None).unwrap());
    let mut game = GameData::open(&dump, sd.as_ref()).unwrap();
    let mut save = empty_save();
    let trainer = Trainer::read(&save);
    let list = crate::all::every_pokemon(&mut game, &trainer, crate::editor::Origin::default());
    let count = list.len();
    let entries = crate::all::entries(&game);
    let names: Vec<String> = entries.iter().map(|&(species, form)| gen6_species_base::species_form_name(species.into(), form.into())).collect();
    // The Pokémon of the game, then the ones of the packs, each part by number and by form. No form is missing, the ones of a battle too.
    let is_added = |&(species, form): &(u16, u8)| gen6_species_base::extras::data(species.into(), form.into()).is_some();
    assert!(entries.is_sorted_by_key(|entry| (is_added(entry), *entry)));
    let own = entries.iter().take_while(|entry| !is_added(entry)).count();
    println!("{own} of the game, {} of the packs", count - own);
    assert!(own > 721 && entries[..own].iter().all(|&(species, _)| species <= 721));
    assert_eq!(count, entries.len());
    let missing: Vec<(usize, usize)> = gen6_species_base::extras::species_ids()
        .into_iter()
        .flat_map(|species| (0..game.form_count(species as u16)).map(move |form| (species, form)))
        .filter(|&(species, form)| !entries.contains(&(species as u16, form as u8)) && !gen6_species_base::extras::is_retired(species, form))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    for wanted in ["Venusaur-Mega", "Charizard-Mega-X", "Charizard-Mega-Y", "Aegislash-Blade"] {
        assert!(names.iter().any(|name| name == wanted), "{wanted}");
    }
    for (new, &(species, form)) in list.iter().zip(&entries) {
        assert_eq!(new.species(), species);
        assert!(new.form() == form || form >= 32 || gen6_species_base::extras::gender_number_of_form(species.into(), form.into()) == Some(new.gender()), "{species}-{form}");
    }
    println!("{count} Pokémon: {}", names.join(", "));
    let count = count.min(crate::data::BOX_COUNT * crate::data::BOX_SLOTS);
    crate::data::set_boxed(&mut save, 30, 29, &list[0]);
    assert_eq!(crate::all::fill(&mut save, &mut list.into_iter(), 1), count);
    assert_eq!((crate::data::box_name(&save, 0), crate::data::box_name(&save, 30)), ("BOX 1".to_string(), "BOX 31".to_string()));
    assert_eq!(crate::data::boxed(&save, 30, 29).is_empty(), count < crate::data::BOX_COUNT * crate::data::BOX_SLOTS, "the boxes are replaced");
    let first = crate::data::boxed(&save, 0, 0);
    assert_eq!((first.species(), first.form(), first.is_shiny(), first.item()), (1, 0, false, 0));
    assert_eq!(game.level(1, 0, first.experience()), Some(50));
    assert!(first.move_id(0) != 0 && first.sound);

    let folder = std::env::temp_dir().join(format!("gen6-banks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(crate::bank::current(&folder), 1);
    assert!(crate::data::boxed(&crate::bank::read(&folder, 2, &save).unwrap(), 0, 0).is_empty());
    let mut next = save.clone();
    crate::all::fill(&mut next, &mut std::iter::once(first.clone()), 32);
    crate::bank::write(&folder, 2, &next).unwrap();
    let back = crate::bank::read(&folder, 2, &empty_save()).unwrap();
    assert_eq!(crate::data::boxed(&back, 0, 0).data, first.data);
    assert_eq!((crate::data::box_name(&back, 0), crate::data::box_name(&back, 30)), ("BOX 32".to_string(), "BOX 62".to_string()));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_boxes_after_the_save_have_the_numbers_of_the_pc() {
    let folder = std::env::temp_dir().join(format!("gen6-box-numbers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut save = crate::format::empty_for_test();
    let name = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (own, last) = (name("Box 1"), name("Box 31"));
    let names = save.block_mut(crate::format::BOX_NAMES);
    names[..own.len()].copy_from_slice(&own);
    names[30 * 34..30 * 34 + last.len()].copy_from_slice(&last);
    let mine = name("Shiny");
    names[34..34 + mine.len()].copy_from_slice(&mine);
    // Twice: a file that has the numbers of the PC keeps them.
    for _ in 0..2 {
        let bank = crate::bank::read(&folder, 3, &save).unwrap();
        let names = bank.block(crate::format::BOX_NAMES);
        assert!(names.starts_with(&name("Box 63")));
        assert!(names[34..].starts_with(&mine));
        assert!(names[30 * 34..].starts_with(&name("Box 93")));
        crate::bank::write(&folder, 3, &bank).unwrap();
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn unlocking_sets_one_bit_for_each_piece() {
    let mut owned = [0u8; 46];
    crate::fashion::unlock_all(&mut owned, true);
    let pieces: usize = crate::fashion::fields(true)
        .iter()
        .filter_map(|field| match field.values {
            crate::fashion::Values::Piece(_, count) => Some(usize::from(count)),
            _ => None,
        })
        .sum();
    assert_eq!(owned.iter().map(|byte| byte.count_ones() as usize).sum::<usize>(), pieces);
}

#[test]
fn an_outfit_given_to_a_save_is_owned_and_loads_the_map_again() {
    let mut save = crate::format::empty_for_test();
    let worn = crate::fashion::first_outfit(false);
    crate::fashion::give_outfit(&mut save, false, &worn);
    assert_eq!(crate::fashion::outfit(&save), &worn[..]);
    assert!(crate::data::moves_at_continue(&save));
    assert!(save.block(crate::format::FASHION).iter().any(|&byte| byte != 0));
}
