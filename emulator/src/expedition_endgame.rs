// SPDX-License-Identifier: MPL-2.0
//! Progress reconstructed from the retail save and the local Expansion catalog.

use serde::Deserialize;
use std::{collections::BTreeSet, sync::OnceLock};

pub(crate) const STORY: &str = "Priory.DefeatTiamat";
pub(crate) const INFINITE_DEPTH: &str = "infiniteHighestLevel";
pub(crate) const OWNED_LEVELS: &str = "highestLevelMonsters";
pub(crate) const CASPER: [&str; 4] = [
    "LevelUpChallenge.LevelUpChallenge1",
    "LevelUpChallenge.LevelUpChallenge2",
    "LevelUpChallenge.LevelUpChallenge3",
    "LevelUpChallenge.LevelUpChallenge4",
];
pub(crate) const AWARDS: [(&str, &str); 9] = [
    ("conqueror", "Conqueror"),
    ("tournament_e", "Newcomer"),
    ("tournament_c", "Competitor"),
    ("tournament_s", "Champion"),
    ("beyond_the_ark", "Beyond the Ark"),
    ("abyssal_adept", "Abyssal Adept"),
    ("master_of_the_void", "Master of the Void"),
    ("questmaster", "Questmaster"),
    ("completionist", "Completionist"),
];

#[derive(Deserialize)]
struct Catalog {
    base_quests: Vec<String>,
    expansion_chains: Vec<String>,
    species: Vec<String>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("expedition_endgame_catalog.json")).unwrap())
}

#[derive(Default)]
pub(crate) struct Endgame {
    story: bool,
    tournament_classes: u64,
    depths: u64,
    quests: u64,
    owned: u64,
    casper: u64,
}

impl Endgame {
    pub(crate) fn from_retail(
        quests: &BTreeSet<String>,
        owned: &BTreeSet<String>,
        tournament_index: u64,
        tournament_round: u64,
        depths: u64,
    ) -> Self {
        let catalog = catalog();
        Self {
            story: quests.contains(STORY),
            // The native round advances only on a win. Collecting the class
            // prize advances the index and resets the round to zero.
            tournament_classes: tournament_index
                .saturating_add(u64::from(tournament_round >= 4))
                .min(6),
            depths,
            quests: catalog.base_quests.iter().chain(&catalog.expansion_chains)
                .filter(|key| quests.contains(*key)).count() as u64,
            owned: catalog.species.iter().filter(|key| owned.contains(*key)).count() as u64,
            casper: CASPER.iter().filter(|key| quests.contains(**key)).count() as u64,
        }
    }

    pub(crate) fn from_plist(save: &plist::Value) -> Self {
        use plist::Value;
        let props = save.as_dictionary().and_then(|save| save.get("props")).and_then(Value::as_dictionary);
        let finished = save.as_dictionary().and_then(|save| save.get("flags"))
            .and_then(Value::as_dictionary).and_then(|flags| flags.get("finishedQuests"))
            .and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_string)
            .map(str::to_owned).collect();
        let owned = props.and_then(|props| props.get(OWNED_LEVELS)).and_then(Value::as_dictionary)
            .into_iter().flat_map(|levels| levels.iter())
            .filter(|(_, level)| level.as_unsigned_integer().is_some_and(|level| level > 0))
            .map(|(key, _)| key.to_owned()).collect();
        let tournament = props.and_then(|props| props.get("tournament")).and_then(Value::as_dictionary);
        let tournament_value = |key| tournament.and_then(|data| data.get(key))
            .and_then(Value::as_unsigned_integer).unwrap_or(0);
        let depth = props.and_then(|props| props.get(INFINITE_DEPTH))
            .and_then(Value::as_unsigned_integer).unwrap_or(0);
        Self::from_retail(&finished, &owned, tournament_value("index"), tournament_value("round"), depth)
    }

    pub(crate) fn rows(&self, earlier_awards: u64, earlier_total: u64) -> [(u64, u64, bool); 9] {
        let catalog = catalog();
        let reached = |progress, goal| (u64::min(progress, goal), goal, progress >= goal);
        let mut rows = [
            reached(u64::from(self.story), 1),
            reached(u64::from(self.tournament_classes >= 1), 1),
            reached(u64::from(self.tournament_classes >= 3), 1),
            reached(u64::from(self.tournament_classes >= 6), 1),
            reached(self.depths, 1),
            reached(self.depths, 50),
            reached(self.depths, 100),
            reached(self.quests, (catalog.base_quests.len() + catalog.expansion_chains.len()) as u64),
            (0, 3, false),
        ];
        let other_awards = earlier_awards + rows[..8].iter().filter(|row| row.2).count() as u64;
        let requirements = [
            other_awards == earlier_total + 8,
            self.owned == catalog.species.len() as u64,
            self.casper == CASPER.len() as u64,
        ];
        rows[8] = reached(requirements.into_iter().filter(|&done| done).count() as u64, 3);
        rows
    }

    pub(crate) fn collection_counts(&self) -> (u64, u64, u64, u64) {
        (self.owned, catalog().species.len() as u64, self.casper, CASPER.len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retroactive_rank_requires_the_final_win_even_before_claiming_the_prize() {
        let empty = BTreeSet::new();
        let before = Endgame::from_retail(&empty, &empty, 5, 3, 49).rows(0, 11);
        assert!(before[1].2 && before[2].2 && !before[3].2);
        assert!(!before[5].2);
        let won = Endgame::from_retail(&empty, &empty, 5, 4, 50).rows(0, 11);
        assert!(won[3].2 && won[5].2 && !won[6].2);
        assert!(Endgame::from_retail(&empty, &empty, 6, 0, 100).rows(0, 11)[3].2);
    }

    #[test]
    fn completionist_requires_all_other_awards_casper_and_ever_owned_forms() {
        let catalog = catalog();
        let quests = catalog.base_quests.iter().chain(&catalog.expansion_chains).cloned().collect();
        let mut owned: BTreeSet<_> = catalog.species.iter().cloned().collect();
        assert_eq!(catalog.base_quests.len(), 140);
        assert_eq!(catalog.expansion_chains.len(), 39);
        assert_eq!(owned.len(), 353);
        let completed = Endgame::from_retail(&quests, &owned, 6, 0, 100).rows(11, 11);
        assert_eq!(completed[7], (179, 179, true));
        assert_eq!(completed[8], (3, 3, true));
        owned.remove("Crystaldragon02");
        let incomplete = Endgame::from_retail(&quests, &owned, 6, 0, 100).rows(10, 11);
        assert_eq!(incomplete[8], (1, 3, false));
    }
}
