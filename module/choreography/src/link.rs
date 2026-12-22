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

//! The link between a new move and its choreography.
//!
//! The game finds the choreography of a move in the file `119 + the number of the move` of the archive of the choreographies. A new move
//! has no file there: Gen6 Studio writes the file on the SD card (`choreography/<file>.bin`), and the plugin gives it to the game. This
//! module makes, reads and removes that file, and reads and changes the animation that the Pokémon plays.

use crate::move_choreography::{kind_of, MoveChoreography, Step, Value};
use crate::{file_of_no_move, schema, ARCHIVE, FOLDER};
use gen6_core::{Dump, Garc, SdCard};

/// The kinds of steps that make a Pokémon play an animation of its own, the first one first: the animation of an attack, the usual one
/// and the direct one.
const POSE_KINDS: [u16; 3] = [13, 12, 207];

/// The number of the file of the choreography of a move.
pub fn file_of_move(id: usize) -> usize {
    file_of_no_move() + id
}

/// Where the file of a choreography is on the SD card.
pub fn path_of_file(file: usize) -> String {
    format!("{FOLDER}/{file}.bin")
}

/// True when the SD card has a choreography for the move.
pub fn has_file(sd: &SdCard, id: usize) -> bool {
    sd.read(&path_of_file(file_of_move(id))).is_some()
}

/// The choreography that the SD card has for a move.
pub fn read(sd: &SdCard, id: usize) -> Option<MoveChoreography> {
    let bytes = sd.read(&path_of_file(file_of_move(id)))?;
    let bytes = if gen6_core::lz::is_compressed(&bytes) { gen6_core::lz::decompress(&bytes).ok()? } else { bytes };
    MoveChoreography::parse(&bytes).ok()
}

/// Writes the choreography of a move on the SD card. The file is not compressed, like the files of the game.
pub fn write(sd: &SdCard, id: usize, choreography: &mut MoveChoreography) -> Result<(), String> {
    choreography.fit_header();
    sd.write(&path_of_file(file_of_move(id)), &choreography.to_bytes()).map(|_| ())
}

/// A start for the choreography of a new move: a real move of the game, with the steps that a beginner needs to change.
pub struct Template {
    pub name: &'static str,
    /// What the choreography does and what to change in it.
    pub help: &'static str,
    /// The move of the game that it is a copy of.
    pub example: usize,
}

/// The templates, the first one first.
pub const TEMPLATES: [Template; 4] = [
    Template { name: "Attack that touches the target", help: "Like Tackle. The camera follows, the attacker moves and hits, the target is hurt and loses its HP. Change the effect (Effect Spawn) and the sound (Sound 3 Play).", example: 33 },
    Template { name: "Attack from a distance", help: "Like Thunder Shock. The attacker sends two effects at the target, then the target is hurt and loses its HP. Change the effects (Effect Spawn) and the sounds (Sound 3 Play).", example: 84 },
    Template { name: "Status move on the target", help: "Like Growl. The attacker plays an animation and a cry, and an effect shows on the target. Change the effect (Effect Spawn).", example: 45 },
    Template { name: "Status move on the user", help: "Like Harden. The background changes color and an effect shows on the user. Change the effect (Effect Spawn) and the colors (Backdrop Color).", example: 106 },
];

/// What a new choreography starts from: one of the [`TEMPLATES`], nothing, or the choreography of a move of the game.
pub struct Start {
    /// The number of the template, or `TEMPLATES.len()` for an empty choreography, or the number after it for a copy of a move.
    pub choice: usize,
    /// The move of the game for a copy.
    pub copy_of: usize,
}

impl Default for Start {
    fn default() -> Self {
        Start { choice: 0, copy_of: 1 }
    }
}

impl Start {
    /// The move of the game that the choreography is copied from, or `None` for an empty one.
    pub fn source(&self) -> Option<usize> {
        match self.choice {
            at if at < TEMPLATES.len() => Some(TEMPLATES[at].example),
            at if at == TEMPLATES.len() => None,
            _ => Some(self.copy_of),
        }
    }

    /// The menu of the starts, with what the chosen one does under it.
    pub fn ui(&mut self, ui: &mut gen6_ui::egui::Ui, id_salt: &str) {
        let mut names: Vec<String> = TEMPLATES.iter().map(|template| template.name.to_string()).collect();
        names.push("An empty choreography".to_string());
        names.push("A copy of a move of the game".to_string());
        ui.vertical(|ui| {
            let combo = gen6_ui::menu::ComboBox::from_id_salt((id_salt, "start")).selected_text(names[self.choice.min(names.len() - 1)].clone()).width(260.0).show_ui(ui, |ui| {
                for (at, name) in names.iter().enumerate() {
                    gen6_ui::widget::menu_value(ui, &mut self.choice, at, name);
                }
            });
            let places: Vec<usize> = (0..names.len()).collect();
            gen6_ui::focus::combo_arrows(ui, &combo.response, &mut self.choice, &places);
            match self.choice {
                at if at < TEMPLATES.len() => {
                    ui.label(gen6_ui::widget::hint(TEMPLATES[at].help));
                }
                at if at == TEMPLATES.len() => {
                    ui.label(gen6_ui::widget::hint("No step: add them one by one."));
                }
                _ => {
                    let mut move_id = self.copy_of as u16;
                    if gen6_species_base::move_menu(ui, &format!("{id_salt}_copy"), &mut move_id, 260.0) {
                        self.copy_of = usize::from(move_id);
                    }
                }
            }
        });
    }
}

/// Makes the choreography of a move: with no step, or as a copy of the choreography of a move of the game (`copy_of`).
pub fn create(sd: &SdCard, dump: Option<&Dump>, id: usize, copy_of: Option<usize>) -> Result<(), String> {
    let mut choreography = match copy_of {
        None => MoveChoreography::empty(),
        Some(game_move) => {
            let dump = dump.ok_or("The dump of the game is not chosen.")?;
            let garc = Garc::open(&dump.archive(ARCHIVE))?;
            let file = file_of_move(game_move);
            let bytes = garc.first_file_decompressed(file).ok_or_else(|| format!("The move {game_move} has no choreography in the game."))?;
            MoveChoreography::parse(&bytes)?
        }
    };
    write(sd, id, &mut choreography)
}

/// Takes the choreography of a move away.
pub fn remove(sd: &SdCard, id: usize) -> Result<(), String> {
    sd.remove(&path_of_file(file_of_move(id))).map(|_| ())
}

/// The animations that a Pokémon can play: the number and the name.
pub fn animations() -> Vec<(i32, &'static str)> {
    schema::ENUMS.iter().find(|(name, _)| *name == "PokemonPose").map(|(_, list)| list.iter().map(|&(name, number)| (number, name)).collect()).unwrap_or_default()
}

fn pose_param(step: &Step) -> Option<&'static schema::Param> {
    kind_of(step.kind)?.params.iter().find(|param| param.name == "pose")
}

fn who_param(step: &Step) -> Option<&'static schema::Param> {
    kind_of(step.kind)?.params.iter().find(|param| param.name == "who")
}

impl MoveChoreography {
    /// The place of the step that gives the attacker its animation: the first step of an attack animation, else the first of the others.
    fn attacker_animation_step(&self) -> Option<usize> {
        POSE_KINDS.iter().find_map(|&kind| self.steps.iter().position(|step| step.kind == kind && matches!(who_param(step).map(|who| step.value(who)), Some(Value::Int(0)))))
    }

    /// The animation that the attacker plays: the one of the step that gives it, or `None` when no step does.
    pub fn attacker_animation(&self) -> Option<i32> {
        let step = &self.steps[self.attacker_animation_step()?];
        match step.value(pose_param(step)?) {
            Value::Int(pose) => Some(pose),
            _ => None,
        }
    }

    /// Gives the attacker an animation: the first step that gives one changes, or a step is added at the first frame.
    pub fn set_attacker_animation(&mut self, pose: i32) {
        let place = match self.attacker_animation_step() {
            Some(place) => place,
            None => {
                let Some(step) = MoveChoreography::new_step(POSE_KINDS[0], 0, 0) else { return };
                self.steps.insert(0, step);
                0
            }
        };
        if let Some(param) = pose_param(&self.steps[place]) {
            self.steps[place].set_value(param, &Value::Int(pose));
        }
    }
}

/// The file of the names that the user gave to the new effects: a line for each one, the number, a comma, then the name. The names are
/// for the pages of the studio only: the game does not read them.
const EFFECT_NAMES_FILE: &str = "effect_names.csv";

/// The names of the new effects: the number of the file and its name.
pub fn new_effect_names(sd: &SdCard) -> Vec<(usize, String)> {
    let Some(bytes) = sd.read(EFFECT_NAMES_FILE) else { return Vec::new() };
    String::from_utf8_lossy(&bytes).lines().filter_map(|line| line.split_once(',')).filter_map(|(number, name)| Some((number.trim().parse().ok()?, name.trim().to_string()))).collect()
}

/// Gives a new effect a name. An empty name takes the name away.
pub fn set_new_effect_name(sd: &SdCard, number: usize, name: &str) -> Result<(), String> {
    let mut names = new_effect_names(sd);
    names.retain(|(known, _)| *known != number);
    let name = name.replace(['\n', '\r', ','], " ").trim().to_string();
    if !name.is_empty() {
        names.push((number, name));
    }
    names.sort_unstable();
    let text: String = names.iter().map(|(number, name)| format!("{number},{name}\n")).collect();
    sd.write(EFFECT_NAMES_FILE, text.as_bytes()).map(|_| ())
}

/// The key of the memory of the window where the page Choreography is asked to open a file.
const REQUEST: &str = "choreography_requested_file";

/// Asks the page Choreography to open the file of a choreography (the next time that it is drawn).
pub fn request_file(ctx: &gen6_ui::egui::Context, file: usize) {
    ctx.data_mut(|d| d.insert_temp(gen6_ui::egui::Id::new(REQUEST), file));
}

/// The file that another page asked the page Choreography to open, once.
pub(crate) fn take_requested_file(ctx: &gen6_ui::egui::Context) -> Option<usize> {
    ctx.data_mut(|d| {
        let key = gen6_ui::egui::Id::new(REQUEST);
        let file = d.get_temp::<usize>(key);
        d.remove::<usize>(key);
        file
    })
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> (std::path::PathBuf, SdCard) {
        let folder = std::env::temp_dir().join(format!("gen6_choreography_link_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(&folder.to_string_lossy()).unwrap();
        (folder, sd)
    }

    #[test]
    fn a_new_move_gets_an_empty_choreography_and_an_animation() {
        let (folder, sd) = card("empty");
        assert!(!has_file(&sd, 900));
        create(&sd, None, 900, None).unwrap();
        assert!(has_file(&sd, 900));
        assert_eq!(path_of_file(file_of_move(900)), format!("choreography/{}.bin", crate::file_of_no_move() + 900));
        let mut choreography = read(&sd, 900).expect("the file is a choreography");
        assert!(choreography.steps.is_empty());
        // No step gives an animation yet: the first one is added at the first frame.
        assert_eq!(choreography.attacker_animation(), None);
        choreography.set_attacker_animation(21);
        assert_eq!(choreography.attacker_animation(), Some(21));
        assert_eq!(choreography.steps.len(), 1);
        // A second change changes the same step.
        choreography.set_attacker_animation(22);
        assert_eq!((choreography.attacker_animation(), choreography.steps.len()), (Some(22), 1));
        write(&sd, 900, &mut choreography).unwrap();
        assert_eq!(read(&sd, 900).unwrap().attacker_animation(), Some(22));
        assert!(animations().iter().any(|&(number, name)| number == 21 && name == "Idle B"));
        remove(&sd, 900).unwrap();
        assert!(!has_file(&sd, 900));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_copy_of_a_game_choreography_has_its_steps() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let (folder, sd) = card("copy");
        let dump = Dump::open(&root).unwrap();
        create(&sd, Some(&dump), 901, Some(1)).unwrap();
        let copy = read(&sd, 901).unwrap();
        assert!(!copy.steps.is_empty());
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Each template is a real choreography with its steps in order, and the animation of the attacker is the one of the example.
    #[test]
    fn the_templates_work_at_once() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let (folder, sd) = card("templates");
        let dump = Dump::open(&root).unwrap();
        let animations = [32, 2, 39, 0];
        for (at, template) in TEMPLATES.iter().enumerate() {
            let start = Start { choice: at, copy_of: 1 };
            assert_eq!(start.source(), Some(template.example));
            create(&sd, Some(&dump), 910 + at, start.source()).unwrap();
            let c = read(&sd, 910 + at).unwrap_or_else(|| panic!("{} is a choreography", template.name));
            assert!(c.steps.len() >= 10 && c.steps.windows(2).all(|pair| pair[0].start <= pair[1].start), "{}", template.name);
            assert!(c.steps.iter().any(|step| kind_of(step.kind).is_some_and(|kind| kind.name == "Effect Spawn")), "{} has an effect", template.name);
            assert_eq!(c.attacker_animation(), Some(animations[at]), "{}", template.name);
        }
        // An empty choreography and a copy are the two other choices.
        assert_eq!(Start { choice: TEMPLATES.len(), copy_of: 5 }.source(), None);
        assert_eq!(Start { choice: TEMPLATES.len() + 1, copy_of: 5 }.source(), Some(5));
        let _ = std::fs::remove_dir_all(folder);
    }
}
