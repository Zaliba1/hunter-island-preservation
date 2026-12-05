// SPDX-License-Identifier: MPL-2.0
//! Repeatable version of the Darandal convoy, using the authored enemy roster.

use super::{id, msg, msg_class, nil, SEL};
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::Environment;
use serde::Deserialize;
use std::sync::OnceLock;

pub(super) const REPLAY: &str = "touchHLEHunterReplayConvoy:";

#[derive(Deserialize)]
struct Campaign {
    quests: Vec<Quest>,
}

#[derive(Deserialize)]
struct Quest {
    id: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    formation: Vec<Enemy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Enemy {
    monster_id: String,
    level: u32,
    #[serde(default = "one")]
    vitality: f32,
    #[serde(default = "one")]
    force: f32,
}

fn one() -> f32 { 1.0 }

fn convoy_roster() -> &'static [Enemy] {
    static CAMPAIGN: OnceLock<Campaign> = OnceLock::new();
    let data = CAMPAIGN.get_or_init(|| {
        serde_json::from_str(include_str!("../../../mods/expedition/campaign.json")).unwrap()
    });
    &data.quests.iter().find(|q| q.id == "blockade").unwrap().steps[1].formation
}

pub(super) fn available(env: &mut Environment, town: id) -> bool {
    let name: id = msg![env; town instanceName];
    if name == nil || to_rust_string(env, name) != "over-106x46" {
        return false;
    }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let finished_key = get_static_str(env, "finishedQuests");
    let finished: id = msg![env; save valueOfFlag:finished_key];
    let story = get_static_str(env, "Priory.DefeatTiamat");
    let convoy = get_static_str(env, "Expedition.HiBlockade2");
    let postgame: bool = msg![env; finished containsObject:story];
    let past_convoy: bool = msg![env; finished containsObject:convoy];
    postgame || past_convoy
}

pub(super) fn is_convoy_replay(env: &Environment, encounter: id) -> bool {
    encounter != nil && env.objc.convoy_replay == encounter
}

pub(super) fn clear(env: &mut Environment, encounter: id) {
    if is_convoy_replay(env, encounter) {
        env.objc.convoy_replay = nil;
    }
}

fn put(env: &mut Environment, dictionary: id, key: &'static str, value: id) {
    let key = get_static_str(env, key);
    () = msg![env; dictionary setObject:value forKey:key];
}

pub(super) fn replay(env: &mut Environment, _class: id, _selector: SEL, _button: id) {
    if env.objc.convoy_replay != nil {
        return;
    }
    let roster = convoy_roster();
    let team: id = msg_class![env; NSMutableArray array];
    for enemy in roster {
        let name = from_rust_string(env, enemy.monster_id.clone());
        let level = enemy.level;
        let monster: id = msg_class![env; Monster monsterOfShortType:name level:level];
        () = msg![env; name release];
        if monster == nil {
            return;
        }
        () = msg![env; team addObject:monster];
    }
    let stats: id = msg_class![env; NSMutableDictionary dictionary];
    let hp: id = msg_class![env; NSNumber numberWithFloat:(roster[0].vitality)];
    let force: id = msg_class![env; NSNumber numberWithFloat:(roster[0].force)];
    put(env, stats, "MaxHP", hp);
    put(env, stats, "Attack", force);
    put(env, stats, "Magic", force);
    let rules: id = msg_class![env; NSMutableDictionary dictionary];
    let no: id = msg_class![env; NSNumber numberWithBool:false];
    let zero: id = msg_class![env; NSNumber numberWithFloat:0.0f32];
    put(env, rules, "allowCapture", no);
    put(env, rules, "xpBonus", zero);
    put(env, rules, "stats", stats);
    let breeder: id = msg_class![env; NSMutableDictionary dictionary];
    let normal = get_static_str(env, "Normal");
    put(env, breeder, "type", normal);
    put(env, breeder, "arguments", rules);
    let arguments: id = msg_class![env; NSMutableDictionary dictionary];
    let beach = get_static_str(env, "BeachCombat.jpg");
    put(env, arguments, "combatBackground", beach);
    put(env, arguments, "enemyTeam", team);
    put(env, arguments, "breeder", breeder);
    let encounter: id = msg_class![env; TownEncounter encounterWithArguments:arguments];
    if encounter == nil {
        return;
    }
    env.objc.convoy_replay = encounter;
    let scene: id = msg_class![env; AwardingBattleNode sceneWithEncounter:encounter];
    let director: id = msg_class![env; CCDirector sharedDirector];
    () = msg![env; director replaceScene:scene];
    if env.options.capture_frames {
        log!("Expansion challenge: Darandal convoy rematch started");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_uses_the_second_darandal_formation() {
        let team = convoy_roster();
        assert_eq!(team.len(), 6);
        assert_eq!(&team[0].monster_id, "Windpenguin03");
        assert_eq!(&team[2].monster_id, "Killerwhale02");
        assert_eq!(team[0].level, 98);
        assert_eq!(team[0].force, 1.59);
    }
}
