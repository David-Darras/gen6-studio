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

//! The status condition that the user adds.
//!
//! The game keeps its status conditions in a fixed list. The new condition takes the place of one of the conditions that are not major
//! (the rules can give and test them). Its file, `status/custom.csv` on the SD card, has the name and that place; its icon is the
//! seventh icon of the page. There is only one.

use gen6_rules::{Action, ActionKind, Condition, ConditionKind, Rule};

/// The file on the SD card.
pub const SD_PATH: &str = "status/custom.csv";
/// The number of the icon of the new condition.
pub const ICON: usize = 7;
/// The longest name.
pub const MAX_NAME: usize = 16;
/// The file of the rules on the SD card.
pub const RULES_PATH: &str = "status/custom_rules.bin";
/// The color of the icon of Bleed (the other colors of the icon come from it).
pub const BLEED_ICON: [u8; 3] = [185, 10, 70];
/// The places that a rule can use, with their names: the value is the number of the engine.
pub fn slots() -> Vec<(i16, &'static str)> {
    gen6_rules::STATUSES.iter().copied().filter(|(value, _)| *value >= 8).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custom {
    pub name: String,
    pub slot: i16,
    /// A Pokémon that has the condition gets no HP back.
    pub stops_healing: bool,
    /// A Pokémon that has the condition does not use the stages that raise its stats.
    pub cancels_boosts: bool,
    /// What the condition does: the rules that every Pokémon of a battle runs.
    pub rules: Vec<Rule>,
}

impl Custom {
    /// A new condition: Bleed. Its place is the first one that a rule can use.
    pub fn new() -> Custom {
        let slot = slots()[0].0;
        Custom { name: "Bleed".into(), slot, stops_healing: true, cancels_boosts: true, rules: bleed_rules(slot) }
    }

    /// Moves the condition to another place: the rules that use the old place use the new one.
    pub fn set_slot(&mut self, slot: i16) {
        let old = self.slot;
        self.slot = slot;
        for rule in &mut self.rules {
            for condition in &mut rule.conditions {
                if matches!(condition.kind, ConditionKind::OwnerHasStatus | ConditionKind::OtherHasStatus) && condition.arg == old {
                    condition.arg = slot;
                }
            }
            for action in &mut rule.actions {
                if matches!(action.kind, ActionKind::GiveStatus | ActionKind::CureStatus | ActionKind::BlockStatus) && action.a == old {
                    action.a = slot;
                }
            }
        }
    }

    /// The bytes of the file of the rules.
    pub fn rules_bytes(&self) -> Vec<u8> {
        let mut out = b"SSTR".to_vec();
        out.extend_from_slice(&[1, 0, self.rules.len() as u8, 0]);
        gen6_rules::write_rules(&mut out, &self.rules);
        out
    }

    /// Reads the file of the rules.
    pub fn read_rules(bytes: &[u8]) -> Result<Vec<Rule>, String> {
        if bytes.len() < 8 || &bytes[..4] != b"SSTR" || bytes[4] != 1 {
            return Err("The file of the rules is not valid.".into());
        }
        gen6_rules::read_rules(&mut gen6_rules::Reader::new(&bytes[8..]), usize::from(bytes[6]))
    }

    /// The name without the characters that the file cannot keep.
    pub fn clean_name(text: &str) -> String {
        text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ').take(MAX_NAME).collect::<String>().trim().to_string()
    }

    pub fn to_csv(&self) -> String {
        format!("# Status condition added in Gen6 Studio.\nname,{}\nslot,{}\nstops_healing,{}\ncancels_boosts,{}\n", self.name, self.slot, u8::from(self.stops_healing), u8::from(self.cancels_boosts))
    }

    pub fn from_csv(text: &str) -> Result<Custom, String> {
        let (mut name, mut slot) = (None, None);
        let (mut stops_healing, mut cancels_boosts) = (false, false);
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if let Some(value) = line.strip_prefix("# name:").or_else(|| line.strip_prefix("name,")) {
                name = Some(Self::clean_name(value));
            } else if line.is_empty() || line.starts_with('#') {
                continue;
            } else if let Some(value) = line.strip_prefix("stops_healing,") {
                stops_healing = value.trim() == "1";
            } else if let Some(value) = line.strip_prefix("cancels_boosts,") {
                cancels_boosts = value.trim() == "1";
            } else if let Some(value) = line.strip_prefix("slot,") {
                let value: i16 = value.trim().parse().map_err(|_| format!("Line {}: the place is not a number.", n + 1))?;
                if !slots().iter().any(|(s, _)| *s == value) {
                    return Err(format!("Line {}: the place {value} is not one that the rules can use.", n + 1));
                }
                slot = Some(value);
            } else {
                return Err(format!("Line {} is not valid.", n + 1));
            }
        }
        match slot {
            Some(slot) => Ok(Custom { name: name.filter(|n| !n.is_empty()).unwrap_or_else(|| "New".into()), slot, stops_healing, cancels_boosts, rules: Vec::new() }),
            None => Err("The file has no line `slot,<number>`.".into()),
        }
    }
}

/// The types that Bleed cannot hit: Rock and Ghost.
const BLEED_IMMUNE: [i16; 2] = [5, 7];

/// The rules of Bleed: a Pokémon that bleeds loses 6% of its maximum HP at the end of each turn (the game asks the end of the turn once for
/// each Pokémon of the battle, so the rule tests that it is the turn of this one), a healing move that it uses stops the
/// bleeding, and a Rock or Ghost Pokémon cannot get it.
pub fn bleed_rules(slot: i16) -> Vec<Rule> {
    let mut damage = Action::new(ActionKind::DamageHp);
    (damage.a, damage.banner) = (6, false);
    let mut cure = Action::new(ActionKind::CureStatus);
    (cure.a, cure.banner) = (slot, false);
    let mut rules = vec![
        Rule { moment: 128, conditions: vec![Condition { kind: ConditionKind::PokemonIsOwner, arg: 0 }, Condition { kind: ConditionKind::OwnerHasStatus, arg: slot }], actions: vec![damage] },
        Rule {
            moment: 176,
            conditions: vec![Condition { kind: ConditionKind::MoveUserIsOwner, arg: 0 }, Condition { kind: ConditionKind::OwnerHasStatus, arg: slot }, Condition { kind: ConditionKind::MoveInGroup, arg: 5 }],
            actions: vec![cure],
        },
    ];
    for kind in BLEED_IMMUNE {
        let mut block = Action::new(ActionKind::BlockStatus);
        (block.a, block.banner) = (slot, false);
        rules.push(Rule { moment: 110, conditions: vec![Condition { kind: ConditionKind::PokemonIsOwner, arg: 0 }, Condition { kind: ConditionKind::OwnerHasType, arg: kind }], actions: vec![block] });
    }
    rules
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_file_goes_both_ways() {
        let custom = Custom { name: "Curse mark".into(), slot: slots()[1].0, stops_healing: true, cancels_boosts: false, rules: Vec::new() };
        assert_eq!(Custom::from_csv(&custom.to_csv()), Ok(custom));
    }

    #[test]
    fn a_wrong_file_is_refused() {
        assert!(Custom::from_csv("slot,3\n").is_err());
        assert!(Custom::from_csv("slot,x\n").is_err());
        assert!(Custom::from_csv("# name: A\n").is_err());
        assert!(Custom::from_csv("what\n").is_err());
    }

    #[test]
    fn the_name_keeps_letters_digits_and_spaces() {
        assert_eq!(Custom::clean_name(" Cur\u{e9}se, mark! 2 "), "Curse mark 2");
        assert_eq!(Custom::clean_name(&"a".repeat(40)).len(), MAX_NAME);
    }

    #[test]
    fn the_rules_go_through_the_file_and_follow_the_place() {
        let mut custom = Custom::new();
        assert_eq!(custom.rules.len(), 4);
        assert!(gen6_rules::problems(&custom.rules, gen6_rules::Context::Ability).is_empty());
        assert_eq!(Custom::read_rules(&custom.rules_bytes()).unwrap(), custom.rules);
        let other = slots()[2].0;
        custom.set_slot(other);
        assert!(custom.rules.iter().all(|r| r.conditions.iter().filter(|c| c.kind == ConditionKind::OwnerHasStatus).all(|c| c.arg == other)));
        assert_eq!(custom.rules[1].actions[0].a, other);
        assert_eq!(custom.rules[2].actions[0].a, other);
        assert!(Custom::read_rules(b"nope").is_err());
    }
}
