// SPDX-License-Identifier: MPL-2.0
//! Roguelike catch-up uses battle XP contributions and story milestones.

use super::{hunter_battle_ai, id, ivar, msg, msg_class, nil, objects};
use crate::frameworks::foundation::ns_string::{get_static_str, to_rust_string};
use crate::Environment;

const PLOT_LEVEL_KEY: &str = "Roguelike.CatchUpStoryLevel.v2";

// Encounter dialogue, catch-up reference, and the quest completed by the
// encounter, if any. The references track nearby ordinary Roguelike teams.
// Solo bosses and script-scaled duels use the same pace as adjacent milestones.
const PLOT_MILESTONES: &[(&str, u32, &str)] = &[
    ("NewGame.FirstEncounterChat", 1, "Orlen.CaptureAWildArkadion"),
    ("NewGame.BanditEncounterChat", 2, ""),
    ("Agramis.DeucalionTestStartChat", 2, "Orlen.RegisterAtAgramisOutpost"),
    ("Eldgard.NowellBattleStartChat", 6, "Windon.ReinforcementToEldgard"),
    ("Eldgard.BeoBattleStartChat", 10, "Eldgard.DefendWall"),
    ("Geat.BeoBattle2StartChat", 13, "Geat.DefeatBeo"),
    ("Geat.NowellBattle2StartChat", 16, "Geat.TalkToBeo"),
    ("Heorot.NowellBattle3StartChat", 19, "Heorot.SaveBeo"),
    ("Heorot.ThravezzatBattleStartChat", 21, "Heorot.CaptureTheKing"),
    ("Earun.GarinBattleStartChat", 23, "Earun.Commotion"),
    ("Theign.ReidiaBattleStartChat", 26, "Earun.FindSanti"),
    ("Arborun.ElizaBattleStartChat", 29, ""),
    ("Arborun.GarinBattleStart2Chat", 31, "Ergan.FindSanti2"),
    ("Arborun.ArborusBattleStartChat", 33, "Arborun.SaveArborus"),
    ("Vasek.DahagBattleEndChat", 34, "Arborun.GreenPath"),
    ("Vasek.FoundNotesChat", 35, "Vasek.WeidmanLab"),
    ("Takran.OhNoDahagChat", 35, ""),
    ("Takran.BarridBattleStartChat", 39, "Takran.StopDrill"),
    ("Takran.DahagFinalBattleStartChat", 41, "Takran.DefeatDahag"),
    ("Handal.RugarBattleStart1Chat", 42, ""),
    ("Handal.AmilBattleStartChat", 44, "Handal.HanClanSponsor"),
    ("Azandal.RugarBattleStart2Chat", 44, ""),
    ("Azandal.HenchmenBattleStartChat", 45, "Azandal.GoToAurandal"),
    ("Aurandal.FirstRoundStartChat", 47, "Aurandal.WinFirstRound"),
    ("Aurandal.SecondRoundStartChat", 48, "Aurandal.WinSecondRound"),
    ("Aurandal.KhaleaHenchmenChat", 49, "Aurandal.RestForFinal"),
    ("Aurandal.GarinTournamentChat", 50, "Aurandal.WinFinalRound"),
    ("MountRakken.WeidmanGoonsChat", 51, ""),
    ("MountRakken.EndOfHeroicChat", 52, ""),
    ("MountRakken.AwakenVulcarexChat", 52, ""),
    ("MountRakken.VulcarexAwakenChat", 53, "Aurandal.SearchForTheScale"),
    ("Sholai.InfamousTwoChat", 54, "Sholai.LookForClues"),
    ("Sholai.IntruderChat", 55, "Sholai.FindHideOut"),
    ("Sholai.PrepareForDefeatChat", 57, "Sholai.ScanCave"),
    ("Kallaku.NoMercyChat", 58, "Sholai.GoToKallaku"),
    ("Yelan.NinjaTechniqueChat", 60, ""),
    ("Yelan.DaranStopChat", 62, ""),
    ("Yelan.BegoneChat", 64, ""),
    ("Yelan.EsapidQuestionChat", 66, "Kallaku.ConvinceFrostSerpent"),
    ("TheTower.DeucalionGuardChat", 68, ""),
    ("TheTower.DeucalionGuardBChat", 70, ""),
    ("TheTower.AsSuspectedChat", 71, ""),
    ("TheTower.DesperateElizaChat", 73, ""),
    ("TheTower.GarinBerzerkChat", 75, ""),
    ("TheTower.DeucalionMissionChat", 76, "Priory.FindDeucalion"),
    ("TheTower.WeidmanPlanChat", 78, ""),
    ("TheTower.TiamatIntroChat", 80, "Priory.DefeatTiamat"),
];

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

fn scene_level(scene: &str) -> Option<u32> {
    PLOT_MILESTONES.iter().find_map(|&(name, level, _)| (scene == name).then_some(level))
}

fn plot_scene(env: &mut Environment, mut event: id) -> Option<u32> {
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
            if let Some(level) = scene_level(&to_rust_string(env, key)) {
                return Some(level);
            }
        }
        event = msg![env; data objectForKey:next_event];
    }
    None
}

fn plot_battle_level(env: &mut Environment, encounter: id, quest_key: id) -> Option<u32> {
    if quest_key != nil {
        let quest: id = msg_class![env; Quest questForName:quest_key];
        if quest != nil {
            let plot: bool = msg![env; quest plot];
            if !plot { return None; }
        }
    }
    // Prefer start and pre-battle scenes. A win event can introduce the next
    // encounter, as in the two guard fights at the Tower entrance.
    if let Some(level) = [16, 20, 12, 24, 32, 40].into_iter().find_map(|offset| {
        let event: id = ivar(env, encounter, offset);
        plot_scene(env, event)
    }) {
        return Some(level);
    }
    // Some set pieces advance the story from a timed event instead.
    let timed: id = ivar(env, encounter, 28);
    let events: id = msg![env; timed allValues];
    objects(env, events).into_iter().filter_map(|event| plot_scene(env, event)).min()
}

fn saved_level(env: &mut Environment, save: id) -> u32 {
    let key = get_static_str(env, PLOT_LEVEL_KEY);
    let value: id = msg![env; save propertyValueForKey:key];
    let level: u32 = msg![env; value unsignedIntValue];
    if level <= PLOT_MILESTONES.last().unwrap().1 { level } else { 0 }
}

fn save_level(env: &mut Environment, save: id, level: u32) {
    let key = get_static_str(env, PLOT_LEVEL_KEY);
    let value: id = msg_class![env; NSNumber numberWithUnsignedInt:level];
    () = msg![env; save setPropertyValue:value forKey:key];
}

pub(super) fn record_plot_level(env: &mut Environment, encounter: id, quest_key: id) -> Option<u32> {
    let level = plot_battle_level(env, encounter, quest_key)?;
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if level <= saved_level(env, save) { return Some(level); }
    save_level(env, save, level);
    if env.options.capture_frames {
        log!("Hunter Roguelike plot battle level: {level}");
    }
    Some(level)
}

fn recover_plot_level(recorded: u32, mut reached: impl FnMut(&'static str, &'static str) -> bool) -> u32 {
    PLOT_MILESTONES.iter().rev().take_while(|&&(_, level, _)| level > recorded)
        .find_map(|&(scene, level, quest)| reached(scene, quest).then_some(level))
        .unwrap_or(recorded)
}

pub(super) fn campaign_level(env: &mut Environment, save: id, recorded: u32) -> u32 {
    let completed: id = msg![env; save completedQuests];
    recover_plot_level(recorded, |scene, quest| {
        let key = get_static_str(env, scene);
        let seen: bool = msg![env; save hasSeenChatDialog:key];
        if seen || quest.is_empty() { return seen; }
        let key = get_static_str(env, quest);
        msg![env; completed containsObject:key]
    })
}

pub(super) fn plot_level(env: &mut Environment, save: id) -> u32 {
    // Preview 21 and 22 stored a raw enemy average. Recover from the actual
    // campaign markers so that a legacy boss value cannot raise the new floor.
    let recorded = saved_level(env, save);
    let reached = campaign_level(env, save, recorded);
    if reached > recorded {
        save_level(env, save, reached);
        if env.options.capture_frames {
            log!("Hunter Roguelike recovered plot level from saved story progress: {reached}");
        }
    }
    reached
}

fn capture_floor(plot_level: u32, max: u32) -> u32 {
    plot_level.saturating_sub(if plot_level >= 76 { 8 } else { 12 }).min(max)
}

fn floor_for_game(env: &mut Environment, reference: u32) -> u32 {
    let settings: id = msg_class![env; GameSettings sharedInstance];
    let formula: id = msg![env; settings xpFormula];
    let max: u32 = msg![env; formula maxLevel];
    capture_floor(reference, max).max(1)
}

// Opening the overview must not write migration data to the save.
pub(in crate::objc) fn visible_capture_floor(env: &mut Environment) -> Option<u32> {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil { return None; }
    let recorded = saved_level(env, save);
    let reference = campaign_level(env, save, recorded);
    Some(floor_for_game(env, reference))
}

pub(super) fn raise_captured_monster(env: &mut Environment, monster: id) {
    if hunter_battle_ai::class_name(env, monster) != Some("Monster") { return; }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let reference = plot_level(env, save);
    let target = floor_for_game(env, reference);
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
    fn capture_floor_uses_the_story_reference_and_the_native_cap() {
        assert_eq!(capture_floor(scene_level("Aurandal.GarinTournamentChat").unwrap(), 99), 38);
        assert_eq!(capture_floor(4, 99), 0);
        assert_eq!(capture_floor(80, 60), 60);
    }

    #[test]
    fn story_references_advance_in_small_steps() {
        for pair in PLOT_MILESTONES.windows(2) {
            let previous = pair[0].1;
            let current = pair[1].1;
            assert!((previous..=previous + 4).contains(&current), "{}", pair[1].0);
        }
        assert_eq!(capture_floor(scene_level("Takran.BarridBattleStartChat").unwrap(), 99), 27);
    }

    #[test]
    fn solo_bosses_follow_their_place_in_the_campaign() {
        for (scene, floor) in [
            ("Heorot.ThravezzatBattleStartChat", 9),
            ("Vasek.DahagBattleEndChat", 22),
            ("MountRakken.VulcarexAwakenChat", 41),
            ("Yelan.EsapidQuestionChat", 54),
            ("TheTower.GarinBerzerkChat", 63),
            ("TheTower.DeucalionMissionChat", 68),
            ("TheTower.WeidmanPlanChat", 70),
            ("TheTower.TiamatIntroChat", 72),
        ] {
            assert_eq!(capture_floor(scene_level(scene).unwrap(), 99), floor, "{scene}");
        }
        assert_eq!(scene_level("Quests.HuntDeer"), None);
    }

    #[test]
    fn saves_use_the_latest_scene_or_completed_plot_quest() {
        let seen = ["NewGame.FirstEncounterChat", "Vasek.DahagBattleEndChat", "Quests.HuntDeer"];
        assert_eq!(recover_plot_level(0, |scene, _| seen.contains(&scene)), 34);
        assert_eq!(recover_plot_level(50, |scene, _| seen.contains(&scene)), 50);
        assert_eq!(recover_plot_level(0, |_, quest| quest == "Aurandal.WinFinalRound"), 50);
        assert_eq!(recover_plot_level(0, |_, quest| quest == "Quests.HuntDeer"), 0);
    }
}
