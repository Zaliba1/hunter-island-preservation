// SPDX-License-Identifier: MPL-2.0
//! Fixed Expedition encounters. Keep the original order, levels, trainer
//! modifiers and pre-shortening XP totals from campaign 2.02.
use plist::Value;

pub(crate) struct Formation {
    key: &'static str,
    original: usize,
    classic: usize,
    v6: usize,
    xp: u32,
    rogue_xp: u32,
}

const FORMATIONS: &[Formation] = &[
    Formation { key: "Expedition.HiSchmelze2", original: 18, classic: 8, v6: 8, xp: 6480, rogue_xp: 7452 },
    Formation { key: "Expedition.HiFeuerwege3", original: 15, classic: 8, v6: 8, xp: 4590, rogue_xp: 5400 },
    Formation { key: "Expedition.HiWaage2", original: 14, classic: 14, v6: 8, xp: 4165, rogue_xp: 4921 },
    Formation { key: "Expedition.HiGeleit2", original: 14, classic: 6, v6: 4, xp: 4429, rogue_xp: 5215 },
    Formation { key: "Expedition.HiEsse1", original: 14, classic: 4, v6: 4, xp: 4368, rogue_xp: 5159 },
    Formation { key: "Expedition.HiBlitz3", original: 13, classic: 10, v6: 8, xp: 4824, rogue_xp: 5700 },
    Formation { key: "Expedition.HiSchicht2", original: 10, classic: 5, v6: 3, xp: 4496, rogue_xp: 5327 },
    Formation { key: "Expedition.HiWaechter1", original: 24, classic: 16, v6: 12, xp: 8080, rogue_xp: 8792 },
];

pub(crate) fn formation(key: &str) -> Option<&'static Formation> {
    FORMATIONS.iter().find(|f| f.key == key)
}

impl Formation {
    pub(crate) fn regional_bonus(&self, bonus: u8) -> u8 {
        bonus.min(3)
    }

    pub(crate) fn budget(&self, roguelike: bool, hardmode: bool) -> Option<u32> {
        if roguelike { Some(self.rogue_xp) }
        else if hardmode || self.classic < self.original { Some(self.xp) }
        else { None }
    }
}

// Some map boundaries contain separate copies of the same encounter.
// Rewrite each copy and check coverage by quest key, not by record count.
#[derive(Default)]
pub(super) struct Coverage(std::collections::BTreeSet<&'static str>);

impl Coverage {
    pub(super) fn complete(&self) -> bool {
        FORMATIONS.iter().all(|rule| self.0.contains(rule.key))
    }
}

pub(super) fn apply(value: &mut Value, v6: bool, seen: &mut Coverage) -> super::Result<()> {
    match value {
        Value::Dictionary(dict) => {
            if let Some(rule) = dict.get("questKey").and_then(Value::as_string).and_then(formation) {
                if let Some(team) = dict.get_mut("monsters").and_then(Value::as_array_mut) {
                    if team.len() != rule.original {
                        return Err(format!("Unexpected formation size for {}", rule.key).into());
                    }
                    team.truncate(if v6 { rule.v6 } else { rule.classic });
                    seen.0.insert(rule.key);
                }
            }
            for child in dict.values_mut() { apply(child, v6, seen)?; }
        }
        Value::Array(items) => {
            for child in items { apply(child, v6, seen)?; }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_listed_encounters_change_and_keep_their_opening_order() {
        for rule in FORMATIONS {
            assert_eq!(rule.regional_bonus(2), 2);
            assert_eq!(rule.regional_bonus(9), 3);
            assert_eq!(rule.budget(true, false), Some(rule.rogue_xp));
            assert_eq!(rule.budget(true, true), Some(rule.rogue_xp));
            assert_eq!(rule.budget(false, true), Some(rule.xp));
            assert_eq!(rule.budget(false, false), (rule.classic < rule.original).then_some(rule.xp));
            let original: Vec<_> = (0..rule.original).map(|i| Value::from(i as u32)).collect();
            for v6 in [false, true] {
                let mut battle = plist::Dictionary::new();
                battle.insert("questKey".into(), Value::from(rule.key));
                battle.insert("monsters".into(), Value::Array(original.clone()));
                let mut value = Value::Dictionary(battle);
                let mut seen = Coverage::default();
                apply(&mut value, v6, &mut seen).unwrap();
                assert!(seen.0.contains(rule.key));
                let team = value.as_dictionary().unwrap()["monsters"].as_array().unwrap();
                assert_eq!(team, &original[..if v6 { rule.v6 } else { rule.classic }]);
            }
        }
        assert!(formation("Expedition.HiSchicht1").is_none());
        assert!(formation("Expedition.HiSchicht2.extra").is_none());
    }
}
