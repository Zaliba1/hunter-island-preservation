// SPDX-License-Identifier: MPL-2.0
//! Save property and dashboard for local Hunter Island activity.

use crate::expedition_achievements::{Progress, PROPERTY as EXPANSION_PROPERTY};
use crate::expedition_endgame::{Endgame, AWARDS as ENDGAME_AWARDS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) const STATISTICS_KEY: &str = "HunterIsland.Statistics.V1";
pub(crate) const HIGHEST_HIT_KEY: &str = "HunterIsland.HighestSingleHit.V1";
pub(crate) const MOST_KNOCKOUTS_KEY: &str = "HunterIsland.MostKnockoutsInOneAbility.V1";
pub(crate) const DEFEAT_KEYS: [&str; 4] = [
    "Roguelike.Defeats.Adventure",
    "Roguelike.Defeats.RankTest",
    "Roguelike.Defeats.Colosseum",
    "Roguelike.Defeats.HighEndTeams",
];
const MAX_PROPERTY_BYTES: usize = 1024 * 1024;
const MAX_TILES: usize = 8192;
const ACHIEVEMENTS: [(&str, &str, u64); 7] = [
    ("first_encounter", "First encounter", 1),
    ("first_victory", "First victory", 1),
    ("explorer", "Explorer", 10),
    ("regular", "Regular at one tile", 25),
    ("field_veteran", "Field veteran", 100),
    ("heavy_hit", "Heavy hit", 500),
    ("triple_ko", "Triple knockout", 3),
];
const EXPANSION_ACHIEVEMENTS: [(&str, &str); 4] = [
    ("cartographer", "Cartographer"),
    ("unscathed", "Unscathed"),
    ("arena_streak", "Arena streak"),
    ("safe_passage", "Safe passage"),
];
const FIELD_ACHIEVEMENTS: usize = ACHIEVEMENTS.len() + EXPANSION_ACHIEVEMENTS.len();
pub(crate) const ACHIEVEMENT_COUNT: usize = FIELD_ACHIEVEMENTS + ENDGAME_AWARDS.len();
pub(crate) const FIELD_MASK: u32 = (1 << FIELD_ACHIEVEMENTS) - 1;
pub(crate) const ENDGAME_MASK: u32 = ((1 << ACHIEVEMENT_COUNT) - 1) & !FIELD_MASK;

pub(crate) fn achievement_id(index: usize) -> &'static str {
    if let Some((id, _, _)) = ACHIEVEMENTS.get(index) {
        id
    } else if let Some((id, _)) = EXPANSION_ACHIEVEMENTS.get(index - ACHIEVEMENTS.len()) {
        id
    } else {
        ENDGAME_AWARDS[index - FIELD_ACHIEVEMENTS].0
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TileCounts {
    encounters: u32,
    wins: u32,
    defeats: u32,
    retreats: u32,
}

impl TileCounts {
    fn resolved(self) -> u64 {
        u64::from(self.wins) + u64::from(self.defeats) + u64::from(self.retreats)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Win,
    Defeat,
    Retreat,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Statistics {
    tiles: BTreeMap<String, TileCounts>,
}

pub(crate) fn tile_coordinates(id: &str) -> Option<(u16, u16)> {
    let (x, y) = id.strip_prefix("over-")?.split_once('x')?;
    let (x, y) = (x.parse::<u16>().ok()?, y.parse::<u16>().ok()?);
    (id == format!("over-{x}x{y}")).then_some((x, y))
}

impl Statistics {
    pub(crate) fn decode(raw: &str) -> Option<Self> {
        if raw.len() > MAX_PROPERTY_BYTES {
            return None;
        }
        let stats: Self = serde_json::from_str(raw).ok()?;
        (stats.tiles.len() <= MAX_TILES
            && stats.tiles.iter().all(|(id, counts)| {
                tile_coordinates(id).is_some()
                    && counts.encounters > 0
                    && u64::from(counts.encounters) >= counts.resolved()
            }))
        .then_some(stats)
    }

    pub(crate) fn start(&mut self, tile: &str) -> bool {
        if tile_coordinates(tile).is_none()
            || (self.tiles.len() >= MAX_TILES && !self.tiles.contains_key(tile))
        {
            return false;
        }
        let counts = self.tiles.entry(tile.to_owned()).or_default();
        let Some(next) = counts.encounters.checked_add(1) else {
            return false;
        };
        counts.encounters = next;
        true
    }

    pub(crate) fn finish(&mut self, tile: &str, outcome: Outcome) -> bool {
        let Some(counts) = self.tiles.get_mut(tile) else {
            return false;
        };
        if counts.resolved() == u64::from(counts.encounters) {
            return false;
        }
        match outcome {
            Outcome::Win => counts.wins += 1,
            Outcome::Defeat => counts.defeats += 1,
            Outcome::Retreat => counts.retreats += 1,
        }
        true
    }

    fn progress(&self, highest_hit: u32, knockouts: u32) -> [u64; ACHIEVEMENTS.len()] {
        let encounters = self.tiles.values().map(|c| u64::from(c.encounters)).sum();
        let wins = self.tiles.values().map(|c| u64::from(c.wins)).sum();
        let most_farmed = self.tiles.values().map(|c| u64::from(c.encounters)).max().unwrap_or(0);
        [encounters, wins, self.tiles.len() as u64, most_farmed, encounters,
         u64::from(highest_hit), u64::from(knockouts)]
    }

    pub(crate) fn field_unlocked(&self, highest_hit: u32, knockouts: u32, expansion: &Progress) -> u32 {
        self.progress(highest_hit, knockouts).into_iter().zip(ACHIEVEMENTS)
            .map(|(progress, (_, _, goal))| progress >= goal)
            .chain(expansion.rows().map(|(_, _, unlocked)| unlocked))
            .enumerate().filter(|(_, unlocked)| *unlocked)
            .fold(0, |mask, (index, _)| mask | (1 << index))
    }

    pub(crate) fn unlocked(&self, highest_hit: u32, knockouts: u32, expansion: &Progress) -> u32 {
        let earlier = self.field_unlocked(highest_hit, knockouts, expansion);
        expansion.endgame.rows(u64::from(earlier.count_ones()), FIELD_ACHIEVEMENTS as u64)
            .into_iter().enumerate().fold(earlier, |mask, (index, row)| {
                mask | (u32::from(row.2) << (FIELD_ACHIEVEMENTS + index))
            })
    }

    pub(crate) fn report(&self, highest_hit: Option<u32>, knockouts: u32, expansion: &Progress) -> Value {
        let mut tiles: Vec<_> = self.tiles.iter().collect();
        tiles.sort_by_key(|(id, counts)| (std::cmp::Reverse(counts.encounters), tile_coordinates(id)));
        let rows: Vec<_> = tiles
            .iter()
            .map(|(id, counts)| {
                let (x, y) = tile_coordinates(id).unwrap();
                json!({"tile": id, "x": x, "y": y, "encounters": counts.encounters,
                       "wins": counts.wins, "defeats": counts.defeats, "retreats": counts.retreats})
            })
            .collect();
        let total = |field: fn(&TileCounts) -> u32| -> u64 {
            self.tiles.values().map(|counts| u64::from(field(counts))).sum()
        };
        let encounters = total(|c| c.encounters);
        let wins = total(|c| c.wins);
        let defeats = total(|c| c.defeats);
        let retreats = total(|c| c.retreats);
        let mut achievements: Vec<_> = ACHIEVEMENTS.into_iter()
            .zip(self.progress(highest_hit.unwrap_or(0), knockouts))
            .map(|((id, title, goal), progress)| {
                json!({"id": id, "title": title, "progress": progress.min(goal),
                       "goal": goal, "unlocked": progress >= goal})
            })
            .collect();
        achievements.extend(EXPANSION_ACHIEVEMENTS.into_iter().zip(expansion.rows())
            .map(|((id, title), (progress, goal, unlocked))| {
                json!({"id": id, "title": title, "progress": progress,
                       "goal": if goal == 0 { None } else { Some(goal) }, "unlocked": unlocked})
            }));
        let earlier = achievements.iter().filter(|award| award["unlocked"] == true).count() as u64;
        achievements.extend(ENDGAME_AWARDS.into_iter().zip(expansion.endgame.rows(earlier, FIELD_ACHIEVEMENTS as u64))
            .map(|((id, title), (progress, goal, unlocked))| {
                json!({"id": id, "title": title, "progress": progress, "goal": goal, "unlocked": unlocked})
            }));
        json!({
            "status": if rows.is_empty() { "tracking_not_started" } else { "tracking_active" },
            "encounters": encounters,
            "wins": wins,
            "defeats": defeats,
            "retreats": retreats,
            "without_result": encounters - wins - defeats - retreats,
            "unique_tiles": rows.len(),
            "most_farmed_tile": rows.first(),
            "tiles": rows,
            "achievements": achievements,
        })
    }
}

pub(crate) fn inspect_save(save: &plist::Value) -> Value {
    let props = save.as_dictionary()
        .and_then(|save| save.get("props"))
        .and_then(plist::Value::as_dictionary);
    let defeat_counts = DEFEAT_KEYS.map(|key| {
        props.and_then(|props| props.get(key))
            .and_then(plist::Value::as_unsigned_integer)
            .filter(|&value| value <= u64::from(u32::MAX))
    });
    let highest_hit = props.and_then(|props| props.get(HIGHEST_HIT_KEY))
        .and_then(plist::Value::as_unsigned_integer)
        .and_then(|amount| u32::try_from(amount).ok());
    let knockouts = props.and_then(|props| props.get(MOST_KNOCKOUTS_KEY))
        .and_then(plist::Value::as_unsigned_integer)
        .and_then(|amount| u32::try_from(amount).ok()).unwrap_or(0);
    let mut expansion = props.and_then(|props| props.get(EXPANSION_PROPERTY))
        .and_then(plist::Value::as_string).and_then(Progress::decode).unwrap_or_default();
    expansion.endgame = Endgame::from_plist(save);
    let overworld = match props.and_then(|props| props.get(STATISTICS_KEY)) {
        Some(value) => value.as_string().and_then(Statistics::decode)
            .map_or_else(|| json!({"status": "invalid_statistics"}), |stats| stats.report(highest_hit, knockouts, &expansion)),
        None => Statistics::default().report(highest_hit, knockouts, &expansion),
    };
    json!({
        "defeats": {
            "total": defeat_counts.iter().copied().flatten().sum::<u64>(),
            "adventure": defeat_counts[0],
            "rank_tests": defeat_counts[1],
            "colosseum": defeat_counts[2],
            "high_end_teams": defeat_counts[3],
        },
        "highest_single_hit": highest_hit,
        "overworld": overworld,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_outcomes_and_achievements_round_trip() {
        let mut stats = Statistics::default();
        for x in 1..11 {
            assert!(stats.start(&format!("over-{x}x3")));
        }
        for _ in 0..24 {
            assert!(stats.start("over-8x3"));
        }
        assert!(stats.finish("over-8x3", Outcome::Win));
        assert!(stats.finish("over-8x3", Outcome::Retreat));
        assert!(stats.finish("over-2x3", Outcome::Defeat));
        assert!(!stats.finish("over-2x3", Outcome::Win));
        let decoded = Statistics::decode(&serde_json::to_string(&stats).unwrap()).unwrap();
        let expansion = Progress::default();
        let report = decoded.report(Some(650), 3, &expansion);
        assert_eq!(report["encounters"], 34);
        assert_eq!(report["wins"], 1);
        assert_eq!(report["defeats"], 1);
        assert_eq!(report["retreats"], 1);
        assert_eq!(report["without_result"], 31);
        assert_eq!(report["most_farmed_tile"]["tile"], "over-8x3");
        assert_eq!(report["most_farmed_tile"]["encounters"], 25);
        assert_eq!(report["tiles"][1]["tile"], "over-1x3");
        assert_eq!(report["achievements"][3]["unlocked"], true);
        assert_eq!(report["achievements"][4]["unlocked"], false);
        assert_eq!(report["achievements"][5]["unlocked"], true);
        assert_eq!(report["achievements"][6]["id"], "triple_ko");
        assert_eq!(report["achievements"][6]["unlocked"], true);
        assert_eq!(decoded.unlocked(650, 2, &expansion) ^ decoded.unlocked(650, 3, &expansion), 1 << 6);
    }

    #[test]
    fn legacy_defeats_survive_missing_or_invalid_encounter_tracking() {
        let mut props = plist::Dictionary::new();
        props.insert(DEFEAT_KEYS[0].into(), 5u32.into());
        props.insert(DEFEAT_KEYS[2].into(), 2u32.into());
        let inspect = |props: plist::Dictionary| {
            let mut save = plist::Dictionary::new();
            save.insert("props".into(), plist::Value::Dictionary(props));
            inspect_save(&plist::Value::Dictionary(save))
        };
        let legacy = inspect(props.clone());
        assert_eq!(legacy["defeats"]["total"], 7);
        assert_eq!(legacy["defeats"]["rank_tests"], Value::Null);
        assert_eq!(legacy["overworld"]["status"], "tracking_not_started");
        assert_eq!(legacy["overworld"]["most_farmed_tile"], Value::Null);
        assert_eq!(legacy["highest_single_hit"], Value::Null);
        props.insert(HIGHEST_HIT_KEY.into(), 501u32.into());
        let from_battle_only = inspect(props.clone());
        assert_eq!(from_battle_only["highest_single_hit"], 501);
        assert_eq!(from_battle_only["overworld"]["achievements"][5]["unlocked"], true);
        props.insert(STATISTICS_KEY.into(), r#"{"tiles":{"over-1x3":{"encounters":1,"wins":2,"defeats":0,"retreats":0}}}"#.into());
        let invalid = inspect(props);
        assert_eq!(invalid["defeats"]["total"], 7);
        assert_eq!(invalid["overworld"]["status"], "invalid_statistics");
    }
}
