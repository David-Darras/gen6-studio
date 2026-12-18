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

//! The editor of the rules: the menus that build the reactions of an ability, of a move or of an item. It is used by the pages of the
//! three of them.

use crate::{moments, rule_sentence, ActionKind, Argument, Condition, ConditionKind, Context, Rule, Action};
use crate::{moment_label, stats_or_all, statuses_or_any, target_label, DAMAGE_KINDS, MAX_ACTIONS, MAX_CONDITIONS, MAX_RULES, MOVE_FLAGS, MOVE_GROUPS, STATS, STATUSES, TARGETS, TERRAINS, WEATHERS};
use crate::{ACTION_GROUPS, CONDITION_GROUPS};
use sango_species_base::battle_icons;
use sango_ui::picker::Group;
use sango_ui::theme::color;
use sango_ui::{egui, widget};

/// A menu of a list of values. Gives true when the value changed.
fn pick(ui: &mut egui::Ui, salt: impl std::hash::Hash, value: &mut i16, list: &[(i16, &str)]) -> bool {
    let before = *value;
    let shown = list.iter().find(|(v, _)| v == value).map_or_else(|| "?".to_string(), |(v, name)| sango_ui::picker::numbered(v, sango_ui::picker::max_of(list.iter().map(|(v, _)| *v)), name));
    let combo = sango_ui::menu::ComboBox::from_id_salt(salt).selected_text(shown).show_ui(ui, |ui| {
        for (v, name) in list {
            sango_ui::widget::menu_value(ui, value, *v, &sango_ui::picker::numbered(v, sango_ui::picker::max_of(list.iter().map(|(v, _)| *v)), name));
        }
    });
    let values: Vec<i16> = list.iter().map(|(v, _)| *v).collect();
    sango_ui::focus::combo_arrows(ui, &combo.response, value, &values);
    *value != before
}

/// A menu of the conditions or of the actions, in groups, with a search box. Gives the kind that the user chose.
fn kind_menu<K: Copy + PartialEq>(ui: &mut egui::Ui, salt: &str, width: f32, kind: K, groups: &[(&str, &[K])], number: fn(K) -> u16, label: fn(K) -> &'static str) -> K {
    let mut chosen = number(kind);
    sango_ui::picker::picker(ui, salt, &sango_ui::picker::numbered(number(kind), sango_ui::picker::max_of(groups.iter().flat_map(|(_, kinds)| kinds.iter().map(|&k| number(k)))), label(kind)), width, &mut chosen, None, || {
        groups.iter().map(|(title, kinds)| Group { title: title.to_string(), entries: kinds.iter().map(|&k| (number(k), sango_ui::picker::numbered(number(k), sango_ui::picker::max_of(groups.iter().flat_map(|(_, kinds)| kinds.iter().map(|&k| number(k)))), label(k)))).collect() }).collect()
    });
    groups.iter().flat_map(|(_, kinds)| kinds.iter().copied()).find(|&k| number(k) == chosen).unwrap_or(kind)
}

/// A menu of the moves or of the abilities of the game, by their names, with a search box.
fn name_menu(ui: &mut egui::Ui, salt: &str, value: &mut i16, names: sango_species_base::live::Names) {
    let mut chosen = (*value).max(0) as u16;
    let shown = sango_ui::picker::numbered(chosen, names.len(), &sango_species_base::live::name_in(&names, usize::from(chosen)));
    let changed = sango_ui::picker::picker(ui, salt, &shown, 220.0, &mut chosen, None, || {
        let entries = names.iter().enumerate().filter(|(_, name)| !name.is_empty()).map(|(place, name)| (place as u16 + 1, sango_ui::picker::numbered(place + 1, names.len(), name))).collect();
        vec![Group { title: String::new(), entries }]
    });
    if changed {
        *value = chosen as i16;
    }
}

/// The types that a menu lists: the types of the game, then the new types of the user.
fn type_list() -> Vec<(i16, String)> {
    let mut list: Vec<(i16, String)> = sango_species_base::TYPE_NAMES.iter().enumerate().map(|(i, name)| (i as i16, name.to_string())).collect();
    for id in battle_icons::custom_type_ids() {
        list.push((id as i16, battle_icons::custom_type_name(id).unwrap_or_default()));
    }
    list
}

/// The editor of an argument: a menu or a number box.
fn argument_ui(ui: &mut egui::Ui, salt: String, argument: Argument, value: &mut i16) {
    match argument {
        Argument::None => {}
        Argument::Stat => {
            pick(ui, salt, value, &STATS);
        }
        Argument::Weather => {
            pick(ui, salt, value, &WEATHERS);
        }
        Argument::Terrain => {
            pick(ui, salt, value, &TERRAINS);
        }
        Argument::Status => {
            pick(ui, salt, value, &STATUSES);
        }
        Argument::Type => {
            let types = type_list();
            let list: Vec<(i16, &str)> = types.iter().map(|(id, name)| (*id, name.as_str())).collect();
            pick(ui, salt, value, &list);
        }
        Argument::Percent => {
            ui.add(egui::DragValue::new(value).range(1..=100).suffix("% of the maximum HP"));
        }
        Argument::Move => {
            let mut id = (*value).max(0) as u16;
            if sango_species_base::move_menu(ui, &salt, &mut id, 260.0) {
                *value = id as i16;
            }
        }
        Argument::Stages => {
            ui.add(egui::DragValue::new(value).range(-12..=12).suffix(" stages"));
        }
        Argument::Multiplier => {
            ui.add(egui::DragValue::new(value).range(10..=1000).speed(5).suffix("% (150 is x1.5)"));
        }
        Argument::DamageKind => {
            pick(ui, salt, value, &DAMAGE_KINDS);
        }
        Argument::CritStages => {
            ui.add(egui::DragValue::new(value).range(1..=3).suffix(" stages"));
        }
        Argument::StatOrAll => {
            pick(ui, salt, value, &stats_or_all());
        }
        Argument::StatusOrAny => {
            pick(ui, salt, value, &statuses_or_any());
        }
        Argument::Ability => name_menu(ui, &salt, value, sango_species_base::live::abilities()),
        Argument::Species => {
            ui.add(egui::DragValue::new(value).range(1..=721).prefix("species "));
            ui.label(sango_species_base::species_name((*value).max(0) as usize));
        }
        Argument::Power => {
            ui.add(egui::DragValue::new(value).range(1..=250).prefix("power "));
        }
        Argument::MoveFlag => {
            pick(ui, salt, value, &MOVE_FLAGS);
        }
        Argument::MoveGroup => {
            pick(ui, salt, value, &MOVE_GROUPS);
        }
        Argument::Chance => {
            ui.add(egui::DragValue::new(value).range(1..=100).suffix("%"));
        }
        Argument::Priority => {
            ui.add(egui::DragValue::new(value).range(1..=5).suffix(" steps"));
        }
        Argument::Damage => {
            ui.add(egui::DragValue::new(value).range(-100..=999)).on_hover_text("HP of damage. 0: the level of the user. -50: half of the HP of the target.");
        }
        Argument::Forever => {
            let mut forever = *value != 0;
            ui.checkbox(&mut forever, "never stops");
            *value = forever as i16;
        }
    }
}

/// The moment, the conditions and the actions of a rule.
fn rule_ui(ui: &mut egui::Ui, id: &str, number: usize, rule: &mut Rule, context: Context) {
    let salt = |part: &str, i: usize| format!("{id}_{number}_{part}_{i}");
    ui.horizontal(|ui| {
        ui.label("When");
        let combo = sango_ui::menu::ComboBox::from_id_salt(salt("moment", 0)).width(280.0).selected_text(moment_label(rule.moment)).show_ui(ui, |ui| {
            for moment in moments(context) {
                sango_ui::widget::menu_value(ui, &mut rule.moment, moment.value, moment.label).on_hover_text(moment.help);
            }
        });
        let values: Vec<_> = moments(context).iter().map(|m| m.value).collect();
        sango_ui::focus::combo_arrows(ui, &combo.response, &mut rule.moment, &values);
    });
    if let Some(moment) = moments(context).iter().find(|m| m.value == rule.moment) {
        ui.label(widget::hint(moment.help));
    }

    ui.add_space(4.0);
    ui.label(egui::RichText::new("If all of this is true").strong());
    let mut remove = None;
    let mut rows_at = Vec::new();
    let mut dragged = None;
    for (i, condition) in rule.conditions.iter_mut().enumerate() {
        let row = ui.horizontal(|ui| {
            let grip = sango_ui::widget::drag_handle(ui, "Drag the condition to another place");
            if grip.dragged() || grip.drag_stopped() {
                dragged = Some((i, grip.drag_stopped()));
            }
            let kind = kind_menu(ui, &salt("condition", i), 260.0, condition.kind, CONDITION_GROUPS, |k| k as u16, ConditionKind::label);
            widget::help(ui, condition.kind.help());
            if kind != condition.kind {
                *condition = Condition { kind, arg: kind.default_argument() };
            }
            argument_ui(ui, salt("condition_arg", i), condition.kind.argument(), &mut condition.arg);
            if widget::button(ui, "Remove") {
                remove = Some(i);
            }
        });
        rows_at.push(row.response.rect);
    }
    if let Some((from, to)) = sango_ui::widget::drag_rows(ui, &rows_at, dragged, 520.0) {
        sango_ui::widget::move_entry(&mut rule.conditions, from, to);
    }
    if let Some(i) = remove {
        rule.conditions.remove(i);
    }
    if rule.conditions.is_empty() {
        ui.label(widget::hint("No condition: the reaction runs every time."));
    }
    ui.add_enabled_ui(rule.conditions.len() < MAX_CONDITIONS, |ui| {
        if widget::button(ui, "Add a condition") {
            rule.conditions.push(Condition { kind: ConditionKind::PokemonIsOwner, arg: 0 });
        }
    });

    ui.add_space(4.0);
    ui.label(egui::RichText::new("Then").strong());
    let mut remove = None;
    let mut rows_at = Vec::new();
    let mut dragged = None;
    for (i, action) in rule.actions.iter_mut().enumerate() {
        let row = ui.horizontal_wrapped(|ui| {
            let grip = sango_ui::widget::drag_handle(ui, "Drag the action to another place");
            if grip.dragged() || grip.drag_stopped() {
                dragged = Some((i, grip.drag_stopped()));
            }
            let kind = kind_menu(ui, &salt("action", i), 220.0, action.kind, ACTION_GROUPS, |k| k as u16, ActionKind::label);
            widget::help(ui, action.kind.help());
            if kind != action.kind {
                *action = Action { target: action.target, banner: action.banner, ..Action::new(kind) };
            }
            if action.kind.has_target() {
                ui.label("for");
                let combo = sango_ui::menu::ComboBox::from_id_salt(salt("target", i)).width(230.0).selected_text(target_label(action.target)).show_ui(ui, |ui| {
                    for (value, name, help) in TARGETS {
                        sango_ui::widget::menu_value(ui, &mut action.target, value, name).on_hover_text(help);
                    }
                });
                let values: Vec<_> = TARGETS.iter().map(|t| t.0).collect();
                sango_ui::focus::combo_arrows(ui, &combo.response, &mut action.target, &values);
            }
            argument_ui(ui, salt("first", i), action.kind.first(), &mut action.a);
            argument_ui(ui, salt("second", i), action.kind.second(), &mut action.b);
            ui.checkbox(&mut action.banner, "show the banner");
            if widget::button(ui, "Remove") {
                remove = Some(i);
            }
        });
        rows_at.push(row.response.rect);
    }
    if let Some((from, to)) = sango_ui::widget::drag_rows(ui, &rows_at, dragged, 520.0) {
        sango_ui::widget::move_entry(&mut rule.actions, from, to);
    }
    if let Some(i) = remove {
        rule.actions.remove(i);
    }
    ui.add_enabled_ui(rule.actions.len() < MAX_ACTIONS, |ui| {
        if widget::button(ui, "Add an action") {
            rule.actions.push(Action::new(ActionKind::ChangeStat));
        }
    });
    ui.add_space(4.0);
    ui.label(widget::hint(&rule_sentence(rule)));
}

/// The reactions: the rules, with menus. `id` tells this editor from the others on the page.
pub fn rules_editor(ui: &mut egui::Ui, id: &str, rules: &mut Vec<Rule>, context: Context) {
    let mut remove_rule = None;
    let mut rows_at = Vec::with_capacity(rules.len());
    let mut dragged = None;
    for (number, rule) in rules.iter_mut().enumerate() {
        ui.add_space(8.0);
        let frame = egui::Frame::none().fill(color::surface()).stroke(egui::Stroke::new(1.0_f32, color::border())).rounding(egui::Rounding::same(10.0)).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let grip = sango_ui::widget::drag_handle(ui, "Drag the reaction to another place");
                if grip.dragged() || grip.drag_stopped() {
                    dragged = Some((number, grip.drag_stopped()));
                }
                ui.label(egui::RichText::new(format!("Reaction {}", number + 1)).strong());
                if widget::button_styled(ui, egui::RichText::new("Remove the reaction").color(color::WHITE), Some(color::ROSE)) {
                    remove_rule = Some(number);
                }
            });
            rule_ui(ui, id, number, rule, context);
        });
        rows_at.push(frame.response.rect);
    }
    if let Some((from, to)) = sango_ui::widget::drag_rows(ui, &rows_at, dragged, 520.0) {
        sango_ui::widget::move_entry(rules, from, to);
    }
    if let Some(number) = remove_rule {
        rules.remove(number);
    }
    ui.add_space(8.0);
    ui.add_enabled_ui(rules.len() < MAX_RULES, |ui| {
        if widget::button(ui, "Add a reaction") {
            let mut rule = Rule::new();
            rule.moment = moments(context)[0].value;
            if context == Context::Move {
                rule.conditions.clear();
                rule.actions[0].target = 3;
            }
            rules.push(rule);
        }
    });
}

#[cfg(test)]
mod test_menus {
    use super::*;

    #[test]
    fn every_condition_and_every_action_is_in_one_group() {
        let mut conditions: Vec<u16> = CONDITION_GROUPS.iter().flat_map(|(_, kinds)| kinds.iter().map(|&k| k as u16)).collect();
        let mut actions: Vec<u16> = ACTION_GROUPS.iter().flat_map(|(_, kinds)| kinds.iter().map(|&k| k as u16)).collect();
        conditions.sort_unstable();
        actions.sort_unstable();
        let mut all: Vec<u16> = ConditionKind::ALL.iter().map(|&k| k as u16).collect();
        all.sort_unstable();
        assert_eq!(conditions, all);
        let mut all: Vec<u16> = ActionKind::ALL.iter().map(|&k| k as u16).collect();
        all.sort_unstable();
        assert_eq!(actions, all);
    }

    /// With the keys alone: Ctrl and an arrow reach the menu of the action, then the arrows give the next action of its group.
    #[test]
    fn the_keys_change_an_action() {
        let reached = (0..12).any(|walk| (0..4).any(|aside| {
            let mut rules = vec![Rule::new()];
            rules[0].moment = moments(Context::Ability)[0].value;
            rules[0].conditions.clear();
            rules[0].actions = vec![Action::new(ActionKind::Heal)];
            let ctx = egui::Context::default();
            let frame = |rules: &mut Vec<Rule>, key: Option<(egui::Key, egui::Modifiers)>| {
                let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
                let modifiers = key.map_or_else(Default::default, |(_, modifiers)| modifiers);
                let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0)));
                for input in [egui::RawInput { screen_rect: screen, events: events.into_iter().collect(), modifiers, ..Default::default() }, egui::RawInput { screen_rect: screen, ..Default::default() }] {
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            widget::set_page_focus(ctx, true);
                            widget::update_navigation(ui);
                            rules_editor(ui, "test", rules, Context::Ability);
                        });
                    });
                }
            };
            for _ in 0..3 {
                frame(&mut rules, None);
            }
            for _ in 0..walk {
                frame(&mut rules, Some((egui::Key::ArrowDown, egui::Modifiers::CTRL)));
            }
            for _ in 0..aside {
                frame(&mut rules, Some((egui::Key::ArrowUp, egui::Modifiers::CTRL)));
            }
            frame(&mut rules, Some((egui::Key::ArrowDown, egui::Modifiers::NONE)));
            let found = rules[0].actions.first().is_some_and(|action| action.kind == ActionKind::DamageHp);
            found
        }));
        assert!(reached);
    }
}
