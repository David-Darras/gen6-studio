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

//! Changes to the step that the "Play" tab shows: the words of a line, and the numbers that are written in the script of the
//! map for a function of the game.

use crate::run::Kind;
use crate::{draft, ScenePage};
use gen6_core::text::{self, LANGUAGES};
use gen6_core::{Dump, SdCard};
use gen6_script::vm::Origin;
use gen6_script::Amx;
use gen6_ui::{egui, widget};

/// The values of the step that are typed: the step and each value.
#[derive(Default)]
pub struct Typed {
    of: (u16, u16, usize, u16),
    values: Vec<i32>,
    words: String,
    dirty: bool,
}

/// Writes a number in the script of the map, at the place that it comes from.
pub fn patch(amx: &mut Amx, origin: Origin, value: i32) -> Result<(), String> {
    let cell = amx.code.get_mut(origin.cell).ok_or("The number is not found in the script.")?;
    if origin.packed {
        let short = i16::try_from(value).map_err(|_| "This number must stay between -32768 and 32767.")?;
        *cell = (*cell & 0xFFFF) | (i32::from(short) << 16);
    } else {
        *cell = value;
    }
    Ok(())
}

impl ScenePage {
    pub(crate) fn this_step(&mut self, ui: &mut egui::Ui, dump: &Dump, sd: &SdCard) {
        let Some((_, _, scene)) = &self.scene else { return };
        let Some(step) = scene.steps.get(self.step) else { return };
        let of = (self.map, self.script, self.step, self.language);
        let language = usize::from(self.language);
        let line = match step.kind {
            Kind::Say { line, texts: None, .. } => Some(line),
            _ => None,
        };
        let (values, from) = match &step.kind {
            Kind::Action { values, .. } if step.from.iter().any(Option::is_some) => (values.clone(), step.from.clone()),
            _ => (Vec::new(), Vec::new()),
        };
        if line.is_none() && values.is_empty() {
            return;
        }
        let name = match &step.kind {
            Kind::Action { name, .. } => name.clone(),
            _ => String::new(),
        };
        // The same number of the script can give its value to several steps.
        let shared = from.iter().flatten().any(|o| scene.steps.iter().filter(|s| s.from.iter().flatten().any(|other| other == o)).count() > 1);
        if self.typed.of != of || (!self.typed.dirty && self.typed.values != values) {
            let words = line.and_then(|line| self.line(dump, sd, line, None)).unwrap_or_default();
            self.typed = Typed { of, values: values.clone(), words, dirty: false };
        }
        ui.label(widget::title("Change this step"));
        if line.is_some() {
            let edit = ui.add(egui::TextEdit::multiline(&mut self.typed.words).id_salt("step_words").desired_rows(3).desired_width(f32::INFINITY));
            widget::register_focusable(ui, edit.id, edit.rect);
            self.typed.dirty |= edit.changed();
            ui.label(widget::hint(&format!("The line in {}.", LANGUAGES[language].name)));
        } else {
            let params = gen6_script::find_native(&name).map(|n| n.params).unwrap_or_default();
            for (k, value) in self.typed.values.iter_mut().enumerate() {
                if from.get(k).copied().flatten().is_none() {
                    continue;
                }
                let param = params.get(k);
                let title = param.map_or_else(|| format!("Value {}", k + 1), |p| p.name.replace('_', " "));
                let decimal = param.is_some_and(|p| p.kind == "decimal");
                ui.horizontal(|ui| {
                    ui.label(title);
                    let mut held = if decimal { f32::from_bits(*value as u32) } else { *value as f32 };
                    if widget::decimal(ui, &mut held, 1.0, -1_000_000.0..=1_000_000.0).changed() {
                        *value = if decimal { held.to_bits() as i32 } else { held.round() as i32 };
                        self.typed.dirty = true;
                    }
                });
            }
            if shared {
                ui.label(widget::hint("A number that other steps use too changes for all of them."));
            }
        }
        ui.separator();
        if !self.typed.dirty || ui.ctx().wants_keyboard_input() || ui.input(|i| i.pointer.any_down()) {
            return;
        }
        self.typed.dirty = false;
        let result = match line {
            Some(line) => self.save_words(dump, sd, line),
            None => self.save_numbers(dump, sd, &values, &from),
        };
        self.error_of_step = result.err();
        self.loaded = None;
        self.texts.clear();
        self.scene = None;
        self.keep = Some(self.step);
    }

    fn save_words(&self, dump: &Dump, sd: &SdCard, line: usize) -> Result<(), String> {
        let language = usize::from(self.language);
        let file = self.maps.iter().find(|m| m.0 == self.map).map(|m| m.1.texts).ok_or("The map has no texts.")?;
        let mut texts = draft::text_file(dump, sd, language, file)?;
        texts.set_text_growing(line, &self.typed.words)?;
        let path = text::story_sd_path(language, file);
        sd.write(&path, &texts.to_bytes())?;
        sd.mark_changed(&path)
    }

    fn save_numbers(&self, dump: &Dump, sd: &SdCard, before: &[i32], from: &[Option<Origin>]) -> Result<(), String> {
        draft::change_base(dump, sd, self.map, |amx| {
            for ((&new, &old), origin) in self.typed.values.iter().zip(before).zip(from) {
                if let (true, Some(origin)) = (new != old, origin) {
                    if origin.cell >= amx.code.len() {
                        return Err("This number belongs to a scene: change it in the Create tab.".to_string());
                    }
                    patch(amx, *origin, new)?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::run;
    use gen6_core::Garc;
    use gen6_script::MapPart;

    /// With the dump: a number of a step of a script of the game is changed, and the step shows the new one.
    #[test]
    fn a_number_of_the_script_is_changed() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(gen6_script::MAP_ARCHIVE)).unwrap();
        let names = gen6_script::display_names();
        let mut changed = 0;
        for map in 0..40 {
            let Some(bytes) = gen6_script::map_script(&garc, None, map, MapPart::Map) else { continue };
            let Ok(amx) = Amx::parse(&bytes) else { continue };
            for (_, start) in gen6_script::script_numbers(&amx) {
                let scene = run::play(&amx, start, &names, &Default::default(), &mut run::NoWorld);
                let found = scene.steps.iter().enumerate().find_map(|(k, s)| match &s.kind {
                    Kind::Action { values, .. } => s.from.iter().enumerate().find_map(|(v, o)| Some((k, v, (*o)?, values[v]))),
                    _ => None,
                });
                let Some((step, value, origin, old)) = found else { continue };
                let mut edited = amx.clone();
                patch(&mut edited, origin, old.wrapping_add(1)).unwrap();
                let after = run::play(&edited, start, &names, &Default::default(), &mut run::NoWorld);
                if let Some(Kind::Action { values, .. }) = after.steps.get(step).map(|s| &s.kind) {
                    assert_eq!(values[value], old.wrapping_add(1), "map {map}");
                    changed += 1;
                }
            }
        }
        assert!(changed > 50, "{changed} numbers changed");
    }
}
