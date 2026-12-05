// SPDX-License-Identifier: MPL-2.0
//! Roguelike catch-up uses battle XP contributions and a per-slot plot level.

use super::{hunter_battle_ai, id, ivar, msg, msg_class, nil, objects};
use crate::frameworks::foundation::ns_string::{get_static_str, to_rust_string};
use crate::Environment;

const PLOT_LEVEL_KEY: &str = "Roguelike.LastPlotBattleLevel";

// Original plot encounters in campaign order. The levels include the regional
// bonus. Use the lower value where the old save cannot distinguish formations.
// Zero identifies a script-scaled fight whose old level cannot be recovered.
const PLOT_SCENES: &[(&str, u32)] = &[
    ("NewGame.FirstEncounterChat", 1),
    ("NewGame.BanditEncounterChat", 2),
    ("Agramis.DeucalionTestStartChat", 2),
    ("Eldgard.NowellBattleStartChat", 8),
    ("Eldgard.BeoBattleStartChat", 12),
    ("Geat.BeoBattle2StartChat", 14),
    ("Geat.NowellBattle2StartChat", 17),
    ("Heorot.NowellBattle3StartChat", 21),
    ("Heorot.ThravezzatBattleStartChat", 33),
    ("Earun.GarinBattleStartChat", 23),
    ("Theign.ReidiaBattleStartChat", 30),
    ("Arborun.ElizaBattleStartChat", 31),
    ("Arborun.GarinBattleStart2Chat", 32),
    ("Arborun.ArborusBattleStartChat", 35),
    ("Vasek.DahagBattleEndChat", 55),
    ("Vasek.FoundNotesChat", 31),
    ("Takran.OhNoDahagChat", 56),
    ("Takran.BarridBattleStartChat", 41),
    ("Takran.DahagFinalBattleStartChat", 56),
    ("Handal.RugarBattleStart1Chat", 0),
    ("Handal.AmilBattleStartChat", 44),
    ("Azandal.RugarBattleStart2Chat", 0),
    ("Azandal.HenchmenBattleStartChat", 45),
    ("Aurandal.FirstRoundStartChat", 47),
    ("Aurandal.SecondRoundStartChat", 47),
    ("Aurandal.KhaleaHenchmenChat", 47),
    ("Aurandal.GarinTournamentChat", 50),
    ("MountRakken.WeidmanGoonsChat", 48),
    ("MountRakken.EndOfHeroicChat", 52),
    ("MountRakken.AwakenVulcarexChat", 52),
    ("MountRakken.VulcarexAwakenChat", 79),
    ("Sholai.InfamousTwoChat", 54),
    ("Sholai.IntruderChat", 55),
    ("Sholai.PrepareForDefeatChat", 63),
    ("Kallaku.NoMercyChat", 56),
    ("Yelan.NinjaTechniqueChat", 61),
    ("Yelan.DaranStopChat", 63),
    ("Yelan.BegoneChat", 65),
    ("Yelan.EsapidQuestionChat", 99),
    ("TheTower.DeucalionGuardChat", 75),
    ("TheTower.DeucalionGuardBChat", 78),
    ("TheTower.AsSuspectedChat", 73),
    ("TheTower.DesperateElizaChat", 74),
    ("TheTower.GarinBerzerkChat", 75),
    ("TheTower.DeucalionMissionChat", 99),
    ("TheTower.WeidmanPlanChat", 78),
    ("TheTower.TiamatIntroChat", 99),
];

#[derive(Default)]
pub(super) struct BattleExperience {
    pub(super) opponents: Vec<(u32, u32)>,
    pub(super) awarded: u32,
}

pub(super) fn experience(native: u32, multiplier: u32, player_level: u32, opponents: &[(u32, u32)]) -> u32 {
    let (total, deficit) = opponents.iter().fold((0u128, 0u128), |(total, deficit), &(level, xp)| {
        let xp = u128::from(xp);
        (total + xp, deficit + xp * u128::from(level.saturating_sub(player_level)))
    });
    // Each missing level adds 3/40 of the reduced amount. Preserve fractions
    // until the final division, including for low-value awards.
    let weight = total.max(1);
    let adjusted = u128::from(native) * u128::from(multiplier) * (40 * weight + 3 * deficit);
    (adjusted / (80 * weight)).min(u128::from(u32::MAX)) as u32
}

fn plot_scene(env: &mut Environment, mut event: id) -> bool {
    let dictionary = env.objc.get_known_class("NSDictionary", &mut env.mem);
    let string = env.objc.get_known_class("NSString", &mut env.mem);
    let arguments = get_static_str(env, "arguments");
    let chat_key = get_static_str(env, "chatKey");
    let next_event = get_static_str(env, "nextEvent");
    for _ in 0..24 {
        let is_dictionary: bool = msg![env; event isKindOfClass:dictionary];
        if !is_dictionary { break; }
        let data: id = msg![env; event objectForKey:arguments];
        let is_dictionary: bool = msg![env; data isKindOfClass:dictionary];
        if !is_dictionary { break; }
        let key: id = msg![env; data objectForKey:chat_key];
        let is_string: bool = msg![env; key isKindOfClass:string];
        if is_string {
            let key = to_rust_string(env, key);
            if PLOT_SCENES.iter().any(|&(scene, _)| key == scene) {
                return true;
            }
        }
        event = msg![env; data objectForKey:next_event];
    }
    false
}

fn is_plot_battle(env: &mut Environment, encounter: id, quest_key: id) -> bool {
    if quest_key != nil {
        let quest: id = msg_class![env; Quest questForName:quest_key];
        if quest != nil {
            return msg![env; quest plot];
        }
    }
    // These are the retained event definitions from Encounter.initWithArguments:.
    // Some original plot fights have a scene or timed event in place of a quest key.
    if [12, 16, 20, 24, 32, 40].into_iter().any(|offset| {
        let event: id = ivar(env, encounter, offset);
        plot_scene(env, event)
    }) {
        return true;
    }
    let timed: id = ivar(env, encounter, 28);
    let events: id = msg![env; timed allValues];
    objects(env, events).into_iter().any(|event| plot_scene(env, event))
}

fn mean_level(levels: impl Iterator<Item = u32>) -> Option<u32> {
    let (sum, count) = levels.filter(|&level| level > 0)
        .fold((0u64, 0u64), |(sum, count), level| (sum + u64::from(level), count + 1));
    (count != 0).then(|| sum.div_ceil(count) as u32)
}

fn save_level(env: &mut Environment, save: id, level: u32) {
    let key = get_static_str(env, PLOT_LEVEL_KEY);
    let value: id = msg_class![env; NSNumber numberWithUnsignedInt:level];
    () = msg![env; save setPropertyValue:value forKey:key];
}

pub(super) fn record_plot_level(env: &mut Environment, encounter: id, quest_key: id, monsters: impl Iterator<Item = id>) {
    if !is_plot_battle(env, encounter, quest_key) { return; }
    let level = mean_level(monsters.map(|monster| msg![env; monster level]));
    let Some(level) = level else { return };
    let save: id = msg_class![env; UserSavedData sharedInstance];
    save_level(env, save, level);
    if env.options.capture_frames {
        log!("Hunter Roguelike plot battle level: {level}");
    }
}

fn recover_plot_level(mut seen: impl FnMut(&'static str) -> bool) -> Option<u32> {
    PLOT_SCENES.iter().rev().find_map(|&(scene, level)| (level > 0 && seen(scene)).then_some(level))
}

fn plot_level(env: &mut Environment, save: id) -> u32 {
    let key = get_static_str(env, PLOT_LEVEL_KEY);
    let value: id = msg![env; save propertyValueForKey:key];
    let recorded: u32 = msg![env; value unsignedIntValue];
    if recorded != 0 { return recorded; }
    let Some(recovered) = recover_plot_level(|scene| {
        let key = get_static_str(env, scene);
        msg![env; save hasSeenChatDialog:key]
    }) else { return 0 };
    save_level(env, save, recovered);
    if env.options.capture_frames {
        log!("Hunter Roguelike recovered plot level from saved scenes: {recovered}");
    }
    recovered
}

fn capture_floor(plot_level: u32, max: u32) -> u32 {
    plot_level.saturating_sub(12).min(max)
}

pub(super) fn raise_captured_monster(env: &mut Environment, monster: id) {
    if hunter_battle_ai::class_name(env, monster) != Some("Monster") { return; }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let reference = plot_level(env, save);
    let settings: id = msg_class![env; GameSettings sharedInstance];
    let formula: id = msg![env; settings xpFormula];
    let max: u32 = msg![env; formula maxLevel];
    let target = capture_floor(reference, max);
    let original: u32 = msg![env; monster level];
    if original >= target { return; }
    let jobs: id = msg![env; monster jobs];
    for job in objects(env, jobs) {
        let level: u32 = msg![env; job level];
        for _ in level..target {
            () = msg![env; job increaseLevel];
        }
    }
    if env.options.capture_frames {
        let level: u32 = msg![env; monster level];
        log!("Hunter Roguelike capture level: {original} -> {level} (plot {reference})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_xp_and_adds_seven_and_a_half_percent_per_missing_level() {
        assert_eq!(experience(200, 1, 50, &[(50, 200)]), 100);
        assert_eq!(experience(200, 1, 40, &[(50, 200)]), 175);
        assert_eq!(experience(200, 1, 60, &[(50, 200)]), 100);
        assert_eq!(experience(200, 2, 40, &[(50, 200)]), 350);
        assert_eq!(experience(200, 0, 40, &[(50, 200)]), 0);
        assert_eq!(experience(103, 1, 40, &[]), 51);
    }

    #[test]
    fn mixed_enemies_weight_the_deficit_by_native_xp() {
        assert_eq!(experience(400, 1, 40, &[(50, 300), (30, 100)]), 312);
        assert_eq!(experience(3, 1, 20, &[(30, 8)]), 2);
    }

    #[test]
    fn capture_floor_uses_the_plot_average_and_the_native_cap() {
        assert_eq!(capture_floor(mean_level([49, 50, 51].into_iter()).unwrap(), 99), 38);
        assert_eq!(capture_floor(mean_level([50, 51].into_iter()).unwrap(), 99), 39);
        assert_eq!(capture_floor(4, 99), 0);
        assert_eq!(capture_floor(120, 99), 99);
        assert_eq!(mean_level([0].into_iter()), None);
    }

    #[test]
    fn older_saves_use_the_latest_known_plot_scene() {
        let seen = ["NewGame.FirstEncounterChat", "Aurandal.GarinTournamentChat", "Quests.HuntDeer"];
        assert_eq!(recover_plot_level(|scene| seen.contains(&scene)), Some(50));
        assert_eq!(recover_plot_level(|scene| scene == "Quests.HuntDeer"), None);
    }
}
