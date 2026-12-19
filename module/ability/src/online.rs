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

//! The online helpers of the texts of a new ability: the official texts from PokéAPI, and the translation into the other languages with
//! DeepL. A request starts only with a click, runs in its own thread, and the page shows the result when it comes.

use crate::rules::CustomAbility;
use sango_core::online::{self, Official};
use sango_core::setting;
use sango_ui::egui;
use sango_ui::theme::color;
use std::sync::mpsc::{channel, Receiver};

/// What a finished request gives.
enum Done {
    Official(Result<Option<Official>, String>),
    /// The translations: the language, the name and the description.
    Translated(Result<Vec<(usize, String, String)>, String>),
}

/// The state of the two buttons.
#[derive(Default)]
pub struct OnlineUi {
    /// The request that runs: the number of the ability, and where the answer comes.
    pending: Option<(u8, Receiver<Done>)>,
    /// The last message: true when it is an error.
    status: Option<(bool, String)>,
    key: String,
    key_read: bool,
    show_key: bool,
}

/// The languages to translate to, from a language: the two Japanese texts are one translation.
fn targets(from: usize) -> Vec<usize> {
    // The kanji text (1) is a copy of the kana translation (0).
    (0..8).filter(|&language| language != from && language != 1 && !(from < 2 && language == 0)).collect()
}

/// True when a text of a language may be replaced: it is empty, or it is the text that the translation starts from.
fn replaceable(text: &str, source: &str) -> bool {
    text.trim().is_empty() || text == source
}

impl OnlineUi {
    /// Takes the answer of the request when it came, and puts it in the ability.
    fn poll(&mut self, ability: &mut CustomAbility, source: (usize, &str, &str)) {
        let Some((id, receiver)) = &self.pending else { return };
        let Ok(done) = receiver.try_recv() else { return };
        let id = *id;
        self.pending = None;
        if id != ability.id {
            return;
        }
        self.status = Some(match done {
            Done::Official(Err(message)) | Done::Translated(Err(message)) => (true, message),
            Done::Official(Ok(None)) => (true, "PokéAPI does not know this English name. Use Translate instead.".to_string()),
            Done::Official(Ok(Some(official))) => {
                let mut count = 0;
                for language in 0..8 {
                    if let Some(name) = &official.names[language] {
                        ability.names[language] = name.clone();
                        count += 1;
                    }
                    if let Some(text) = &official.descriptions[language] {
                        ability.descriptions[language] = text.clone();
                    }
                }
                (false, format!("Filled {count} languages with the official texts."))
            }
            Done::Translated(Ok(list)) => {
                let (from, name, description) = source;
                let mut count = 0;
                for (language, translated_name, translated_description) in list {
                    let mut changed = false;
                    if replaceable(&ability.names[language], name) && !translated_name.is_empty() {
                        ability.names[language] = translated_name;
                        changed = true;
                    }
                    if replaceable(&ability.descriptions[language], description) && !translated_description.is_empty() {
                        ability.descriptions[language] = translated_description;
                        changed = true;
                    }
                    count += usize::from(changed && language != from);
                }
                (false, format!("Translated: {count} languages changed. The ones you wrote stay as they are."))
            }
        });
    }

    fn start_official(&mut self, ctx: &egui::Context, id: u8, english: String) {
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(Done::Official(online::official_ability(&english)));
            ctx.request_repaint();
        });
        self.pending = Some((id, receiver));
        self.status = None;
    }

    fn start_translation(&mut self, ctx: &egui::Context, id: u8, from: usize, name: String, description: String) {
        let key = self.key.clone();
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let mut texts = vec![name];
                if !description.trim().is_empty() {
                    texts.push(description);
                }
                let mut list = Vec::new();
                for to in targets(from) {
                    let translated = online::translate(&key, from, to, &texts)?;
                    let name = translated[0].clone();
                    let description = translated.get(1).cloned().unwrap_or_default();
                    list.push((to, name.clone(), description.clone()));
                    // One Japanese translation serves the kana and the kanji texts.
                    if to == 0 {
                        list.push((1, name, description));
                    }
                }
                Ok(list)
            })();
            let _ = sender.send(Done::Translated(result));
            ctx.request_repaint();
        });
        self.pending = Some((id, receiver));
        self.status = None;
    }

    /// The buttons under the texts of a new ability, for the language that the page shows.
    pub fn ui(&mut self, ui: &mut egui::Ui, ability: &mut CustomAbility, language: usize) {
        if !self.key_read {
            self.key = setting::deepl_key().unwrap_or_default();
            self.key_read = true;
        }
        let language = language.min(7);
        let name = ability.names[language].clone();
        let description = ability.descriptions[language].clone();
        self.poll(ability, (language, &name, &description));
        let busy = self.pending.is_some();
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            let official = ui.add_enabled(!busy, egui::Button::new("Official texts")).on_hover_text("Looks the English name up on PokéAPI (pokeapi.co) and fills the name and the description of every language it knows. It sends only the English name, and replaces the texts of those languages.");
            if official.clicked() {
                self.start_official(&ctx, ability.id, ability.names[sango_ui::language::ENGLISH].clone());
            }
            let translate = ui.add_enabled(!busy && !self.key.trim().is_empty() && !name.trim().is_empty(), egui::Button::new("Translate")).on_hover_text(format!("Sends the name and the description in {} to DeepL and fills the other languages. A language that you wrote yourself stays as it is: only the empty texts and the texts equal to this one change.", online::language_name(language)));
            if translate.clicked() {
                self.start_translation(&ctx, ability.id, language, name, description);
            }
            if ui.small_button(if self.show_key || self.key.trim().is_empty() { "Hide key" } else { "DeepL key" }).on_hover_text("The key of your DeepL account (free keys exist at deepl.com/pro-api). It stays on this computer.").clicked() {
                self.show_key = !self.show_key;
            }
            if busy {
                ui.spinner();
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        });
        if self.show_key || self.key.trim().is_empty() {
            ui.horizontal(|ui| {
                ui.label(sango_ui::widget::hint("DeepL key"));
                let field = ui.add(egui::TextEdit::singleline(&mut self.key).password(true).desired_width(260.0).hint_text("Paste the key here"));
                if field.changed() {
                    setting::save_deepl_key(&self.key);
                }
            });
        }
        if let Some((is_error, message)) = &self.status {
            ui.label(egui::RichText::new(message).color(if *is_error { color::ROSE } else { color::GREEN }).size(13.0));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_two_japanese_texts_are_one_target() {
        assert_eq!(targets(2), vec![0, 3, 4, 5, 6, 7]);
        assert_eq!(targets(3), vec![0, 2, 4, 5, 6, 7]);
        assert_eq!(targets(0), vec![2, 3, 4, 5, 6, 7]);
        assert_eq!(targets(1), vec![2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn a_written_text_is_not_replaced() {
        assert!(replaceable("", "Pressure"));
        assert!(replaceable("Pressure", "Pressure"));
        assert!(!replaceable("Pression", "Pressure"));
    }
}
