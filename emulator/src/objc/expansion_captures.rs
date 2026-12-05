/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Commit gold-card captures when combat has ended and the player has won.

use super::{After, Environment, get_static_str, id, journal_checkpoint, msg, msg_class, nil, save};

const CAPTURE_PHASE: u32 = 0xa4f7d;
const CAPTURED: u32 = 0x849d1;
const VICTORY_XP: u32 = 0x1a0bd9;
const VICTORY_WITHOUT_XP: u32 = 0x1a0c31;
const GRANT_CAPTURES: u32 = 0x96985;
const END_ENCOUNTER: u32 = 0x97b59;
const KEY: &str = "ZalibasExpansion.PendingGoldCaptures.v1";
const GOLD_CARD_LEVEL: u32 = 3;
const CAPTURE_QUEST_EVENT: u32 = 7;

#[derive(Default)]
pub(super) struct State {
    pub(super) using_gold: bool,
    pub(super) committing: bool,
    victory_recorded: bool,
    successful: Vec<id>,
}

pub(super) fn observes(address: u32) -> bool {
    matches!(address, CAPTURE_PHASE | CAPTURED | VICTORY_XP | VICTORY_WITHOUT_XP | GRANT_CAPTURES | END_ENCOUNTER)
}

pub(super) fn before(env: &mut Environment, address: u32, arg: id, ability_source: u32) -> Option<After> {
    match address {
        CAPTURE_PHASE => {
            let source = id::from_bits(ability_source);
            let level: u32 = msg![env; source level];
            let previous = std::mem::replace(&mut env.objc.expansion_save.captures.using_gold, level == GOLD_CARD_LEVEL);
            return Some(After::GoldCaptureAttempt(previous));
        }
        CAPTURED if env.objc.expansion_save.captures.using_gold => {
            env.objc.expansion_save.captures.successful.push(arg);
        }
        VICTORY_XP | VICTORY_WITHOUT_XP => record_victory(env),
        GRANT_CAPTURES if env.objc.expansion_save.captures.victory_recorded => {
            env.objc.expansion_save.captures.committing = true;
            return Some(After::GoldCaptureVictory);
        }
        END_ENCOUNTER => env.objc.expansion_save.captures.successful.clear(),
        _ => {}
    }
    None
}

fn record_victory(env: &mut Environment) {
    let state = &env.objc.expansion_save.captures;
    if state.successful.is_empty() || state.victory_recorded {
        return;
    }
    let battle: id = msg_class![env; Battle sharedInstance];
    let winner: id = msg![env; battle winningTeam];
    let team: u32 = msg![env; winner teamNumber];
    if winner == nil || team != 0 {
        return;
    }
    let save = save(env);
    let key = get_static_str(env, KEY);
    let pending: id = msg![env; save propertyValueForKey:key];
    if pending != nil {
        return;
    }
    let acquired: id = msg![env; battle capturedMonsters];
    let count: u32 = msg![env; acquired count];
    let records: id = msg_class![env; NSMutableArray array];
    for index in 0..count {
        let captured: id = msg![env; acquired objectAtIndex:index];
        if !env.objc.expansion_save.captures.successful.contains(&captured) {
            continue;
        }
        let name: id = msg![env; captured instanceName];
        let level: u32 = msg![env; captured level];
        let tier: u32 = msg![env; captured tier];
        if name == nil || level == 0 {
            return;
        }
        let level: id = msg_class![env; NSNumber numberWithUnsignedInt:level];
        let tier: id = msg_class![env; NSNumber numberWithUnsignedInt:tier];
        let values = env.mem.alloc(12).cast::<id>();
        env.mem.write(values, name);
        env.mem.write(values + 1, level);
        env.mem.write(values + 2, tier);
        let record: id = msg_class![env; NSArray arrayWithObjects:(values.cast_const()) count:3u32];
        env.mem.free(values.cast());
        () = msg![env; records addObject:record];
    }
    let count: u32 = msg![env; records count];
    if count > 0 {
        () = msg![env; save setPropertyValue:records forKey:key];
        env.objc.expansion_save.captures.victory_recorded = true;
        journal_checkpoint(env);
    }
}

pub(super) fn finish_victory(env: &mut Environment) {
    let save = save(env);
    let key = get_static_str(env, KEY);
    () = msg![env; save removeProperty:key];
    env.objc.expansion_save.captures = State::default();
    journal_checkpoint(env);
}

pub(super) fn restore(env: &mut Environment) {
    let state = &env.objc.expansion_save.captures;
    if state.committing || state.victory_recorded {
        return;
    }
    let save = save(env);
    let key = get_static_str(env, KEY);
    let records: id = msg![env; save propertyValueForKey:key];
    let count: u32 = msg![env; records count];
    if !(1..=64).contains(&count) {
        return;
    }
    let mut monsters = Vec::new();
    for index in 0..count {
        let entry: id = msg![env; records objectAtIndex:index];
        let fields: u32 = msg![env; entry count];
        if fields != 3 {
            return;
        }
        let name: id = msg![env; entry objectAtIndex:0u32];
        let level: id = msg![env; entry objectAtIndex:1u32];
        let tier: id = msg![env; entry objectAtIndex:2u32];
        let level: u32 = msg![env; level unsignedIntValue];
        let tier: u32 = msg![env; tier unsignedIntValue];
        if name == nil || level == 0 || tier > 20 {
            return;
        }
        // Use the same constructor and tier increases as Encounter.performWinLogic.
        let monster: id = msg_class![env; Monster monsterOfShortType:name level:level];
        if monster == nil {
            return;
        }
        for _ in 0..tier {
            () = msg![env; monster increaseTier];
        }
        monsters.push(monster);
    }
    env.objc.expansion_save.captures.committing = true;
    let player: id = msg_class![env; Player sharedInstance];
    let target_key = get_static_str(env, "target1");
    for monster in monsters {
        () = msg![env; player addBenchMonster:monster silently:false];
        let arguments: id = msg_class![env; NSDictionary dictionaryWithObject:monster forKey:target_key];
        () = msg![env; player fireQuestEvent:CAPTURE_QUEST_EVENT arguments:arguments];
    }
    finish_victory(env);
}
