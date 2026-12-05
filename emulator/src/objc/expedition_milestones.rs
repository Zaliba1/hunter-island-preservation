// SPDX-License-Identifier: MPL-2.0
//! Native save and scene hooks for the Expansion's campaign achievements.

use super::{expedition_reward_menu, expedition_progress, expedition_statistics, hunter_battle_ai, hunter_defeats, id, msg, msg_class, nil};
use crate::abi::GuestFunction;
use crate::expedition_achievements::Progress;
use crate::expedition_endgame::{Endgame, INFINITE_DEPTH};
use crate::frameworks::foundation::ns_string::to_rust_string;
use crate::hunter_statistics::{ENDGAME_MASK, HIGHEST_HIT_KEY, MOST_KNOCKOUTS_KEY};
use crate::Environment;
use std::collections::BTreeSet;

const SAVE: u32 = 0xdd7cd;
const TOWN_ENTER: u32 = 0x141fbd;
const WORLD_ENTER: u32 = 0x13afd1;
const DUNGEON_ENTERED: u32 = 0x12b8c1;

pub(super) fn completed_quests(env: &mut Environment, save: id) -> BTreeSet<String> {
    let completed: id = msg![env; save completedQuests];
    let mut quests = BTreeSet::new();
    let enumerator: id = msg![env; completed objectEnumerator];
    for _ in 0..2048 {
        let name: id = msg![env; enumerator nextObject];
        if name == nil { break; }
        quests.insert(to_rust_string(env, name).into_owned());
    }

    quests
}

pub(super) fn owned_forms(env: &mut Environment, save: id) -> BTreeSet<String> {
    let mut owned = BTreeSet::new();
    let levels: id = msg![env; save highestLevelsByMonsterType];
    let keys: id = msg![env; levels allKeys];
    let count: u32 = msg![env; keys count];
    for i in 0..count.min(1024) {
        let name: id = msg![env; keys objectAtIndex:i];
        let level: id = msg![env; levels objectForKey:name];
        let level: i32 = msg![env; level intValue];
        if level > 0 {
            owned.insert(to_rust_string(env, name).into_owned());
        }
    }
    owned
}

pub(super) fn campaign(env: &mut Environment, save: id) -> Endgame {
    let quests = completed_quests(env, save);
    let owned = owned_forms(env, save);
    let index: u32 = msg![env; save currentTournamentIndex];
    let round: u32 = msg![env; save currentTournamentRound];
    let depth = hunter_defeats::read_counter(env, save, INFINITE_DEPTH);
    Endgame::from_retail(&quests, &owned, u64::from(index), u64::from(round), u64::from(depth))
}

pub(super) fn unlocked(env: &mut Environment, save: id, progress: &Progress) -> u32 {
    let stats = hunter_defeats::read_statistics(env, save).unwrap_or_default();
    let hit = hunter_defeats::read_counter(env, save, HIGHEST_HIT_KEY);
    let knockouts = hunter_defeats::read_counter(env, save, MOST_KNOCKOUTS_KEY);
    stats.unlocked(hit, knockouts, progress)
}

fn announce(env: &mut Environment, save: id) -> bool {
    if save == nil { return false; }
    let Some(mut progress) = expedition_progress::read(env, save) else { return false };
    progress.endgame = campaign(env, save);
    let unlocked = unlocked(env, save, &progress);
    let rewarded = expedition_reward_menu::grant_achievements(env, save, unlocked);
    let new_badges = unlocked & ENDGAME_MASK & !progress.announced_endgame;
    if new_badges == 0 { return rewarded; }
    progress.announced_endgame |= new_badges;
    if !expedition_progress::write(env, save, &progress) { return rewarded; }
    expedition_statistics::queue_unlocks(env, new_badges);
    true
}

pub(super) fn before_call(env: &mut Environment, save: id, imp: GuestFunction) {
    if imp.addr_with_thumb_bit() != SAVE || !hunter_battle_ai::compatible(env) { return; }
    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    announce(env, save);
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
}

pub(super) fn after_call(env: &mut Environment, scene: id, imp: GuestFunction) {
    let address = imp.addr_with_thumb_bit();
    if !matches!(address, TOWN_ENTER | WORLD_ENTER | DUNGEON_ENTERED) || !hunter_battle_ai::compatible(env) {
        return;
    }
    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    if address == WORLD_ENTER {
        let preview: bool = msg![env; scene mapForDisplayOnly];
        if preview {
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            return;
        }
    }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if announce(env, save) {
        () = msg![env; save safeSaveToFile];
    }
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
}
