// SPDX-License-Identifier: MPL-2.0
//! Save-slot-local prize ledger for the Expansion.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

pub(crate) const PROPERTY: &str = "HunterIsland.ExpansionRewards.V1";
pub(crate) const EGG_MILESTONES: [usize; 3] = [3, 6, 10];
pub(crate) const WISH_PRICE: u32 = 6;
pub(crate) const RANK_PRICE: u32 = 12;
pub(crate) const FIRST_ENCOUNTER_SILVER: u32 = 150;
pub(crate) const FIRST_VICTORY_SILVER: u32 = 250;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Egg {
    Collector,
    Wish,
    RankS,
}

pub(crate) fn egg_species<'a>(
    unlocked: impl IntoIterator<Item = &'a str>,
    owned: &BTreeSet<String>,
    registered: bool,
) -> Vec<&'a str> {
    unlocked
        .into_iter()
        .filter(|&species| {
            !matches!(species, "Crystaldragon01" | "Crystaldragon02")
                && owned.contains(species) == registered
        })
        .collect()
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Rewards {
    pub first_wins: BTreeSet<String>,
    pub marks: u32,
    pub collector_eggs: u32,
    pub wish_vouchers: u32,
    pub rank_vouchers: u32,
    pub endurance_wins: u32,
    rewarded_achievements: u32,
    repeat_streak: VecDeque<String>,
}

impl Rewards {
    pub(crate) fn decode(value: &str) -> Option<Self> {
        if value.len() > 8192 { return None; }
        let data: Self = serde_json::from_str(value).ok()?;
        (data.first_wins.len() <= 10 && data.repeat_streak.len() <= 2
            && data.first_wins.iter().chain(&data.repeat_streak).all(|id| id.len() <= 40)
            && data.repeat_streak.iter().all(|id| data.first_wins.contains(id))
            && data.collector_eggs <= 3).then_some(data)
    }

    pub(crate) fn arena_result(&mut self, team: &str, victory: bool) -> bool {
        if !victory {
            return self.reset_series();
        }
        if self.first_wins.insert(team.to_owned()) {
            self.marks = self.marks.saturating_add(3);
            if EGG_MILESTONES.contains(&self.first_wins.len()) {
                self.collector_eggs += 1;
            }
            self.reset_series();
            return true;
        }
        if let Some(position) = self.repeat_streak.iter().position(|old| old == team) {
            self.repeat_streak.drain(..=position);
        }
        self.repeat_streak.push_back(team.to_owned());
        if self.repeat_streak.len() == 3 {
            self.marks = self.marks.saturating_add(1);
            self.reset_series();
        }
        true
    }

    fn reset_series(&mut self) -> bool {
        let changed = !self.repeat_streak.is_empty();
        self.repeat_streak.clear();
        changed
    }

    pub(crate) fn achievements(&mut self, unlocked: u32) -> (bool, u32) {
        let payable = (1 << 0) | (1 << 1) | (1 << 7) | (1 << 17);
        let new = unlocked & payable & !self.rewarded_achievements;
        self.rewarded_achievements |= new;
        if new & (1 << 7) != 0 { self.wish_vouchers += 1; }
        if new & (1 << 17) != 0 { self.rank_vouchers += 1; }
        let silver = FIRST_ENCOUNTER_SILVER * u32::from(new & 1 != 0)
            + FIRST_VICTORY_SILVER * u32::from(new & 2 != 0);
        (new != 0, silver)
    }

    pub(crate) fn available(&self, egg: Egg) -> bool {
        match egg {
            Egg::Collector => self.collector_eggs > 0,
            Egg::Wish => self.wish_vouchers > 0 || self.marks >= WISH_PRICE,
            Egg::RankS => self.rank_vouchers > 0 || self.marks >= RANK_PRICE,
        }
    }

    pub(crate) fn redeem(&mut self, egg: Egg) -> bool {
        if !self.available(egg) { return false; }
        match egg {
            Egg::Collector => self.collector_eggs -= 1,
            Egg::Wish if self.wish_vouchers > 0 => self.wish_vouchers -= 1,
            Egg::RankS if self.rank_vouchers > 0 => self.rank_vouchers -= 1,
            Egg::Wish => self.marks -= WISH_PRICE,
            Egg::RankS => self.marks -= RANK_PRICE,
        }
        true
    }

    pub(crate) fn endurance_complete(&mut self) {
        if self.endurance_wins == 0 { self.rank_vouchers = self.rank_vouchers.saturating_add(1); }
        self.endurance_wins = self.endurance_wins.saturating_add(1);
        self.marks = self.marks.saturating_add(3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_egg_routes_use_only_eligible_forms_and_keep_quest_species_unique() {
        let owned = ["Known", "FusionOnly", "Crystaldragon01", "Crystaldragon02"]
            .into_iter().map(str::to_owned).collect();
        let available = ["Known", "New", "Crystaldragon01", "Crystaldragon02"];
        assert_eq!(egg_species(available, &owned, false), ["New"]);
        assert_eq!(egg_species(available, &owned, true), ["Known"]);
        assert!(egg_species(["Crystaldragon01", "Crystaldragon02"], &owned, true).is_empty());
    }

    #[test]
    fn only_distinct_first_wins_earn_the_three_collector_eggs() {
        let mut r = Rewards::default();
        for i in 1..=10 {
            let team = i.to_string();
            r.arena_result(&team, true);
            r.arena_result(&team, false);
            assert_eq!(r.collector_eggs as usize, EGG_MILESTONES.iter().filter(|&&n| n <= i).count());
        }
        assert_eq!(r.marks, 30);
        assert!(r.redeem(Egg::Collector));
        for team in ["1", "2", "1", "3"] { r.arena_result(team, true); }
        assert_eq!(r.marks, 31);
        assert_eq!(r.collector_eggs, 2);
    }

    #[test]
    fn vouchers_and_endurance_earnings_are_only_granted_once_where_appropriate() {
        let mut r = Rewards::default();
        let unlocks = 3 | (1 << 7) | (1 << 17);
        assert_eq!(r.achievements(unlocks), (true, 400));
        assert_eq!(r.achievements(unlocks), (false, 0));
        assert!(r.redeem(Egg::Wish));
        assert!(!r.redeem(Egg::Wish));
        r.endurance_complete();
        r.endurance_complete();
        assert_eq!(r.rank_vouchers, 2);
        assert_eq!(r.marks, 6);
    }
}
