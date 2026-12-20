// SPDX-License-Identifier: MPL-2.0
//! Battle activity in the game's own Hunter Island 2.02 save properties.

use super::{expedition_progress, expedition_register, expedition_statistics, hunter_additional_arena, hunter_battle_ai, id, msg, msg_class, nil};
use crate::abi::GuestFunction;
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::cpu::Cpu;
use crate::hunter_statistics::{tile_coordinates, Outcome, Statistics, DEFEAT_KEYS, HIGHEST_HIT_KEY, MOST_KNOCKOUTS_KEY, STATISTICS_KEY};
use crate::mem::Ptr;
use crate::Environment;

const BATTLE_START: u32 = 0x82a01;
const ENCOUNTER_DEALLOC: u32 = 0x964fd;
const ENCOUNTER_WIN: u32 = 0x96985;
const ENCOUNTER_RETREAT: u32 = 0x9715d;
const ENCOUNTER_ABORT: u32 = 0x97171;
const ENCOUNTER_LOSS: u32 = 0x97185;
const DUNGEON_LOSS: u32 = 0x95995;
const ADJUST_HP: u32 = 0xb7391;
const AFTER_HIT_ADJUST: u32 = 0xb89a7;
const ABILITY_START: u32 = 0xb7b75;
const ABILITY_CLEAR: u32 = 0xb8bb5;
const LIVING_DIED: u32 = 0xb9179;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Defeat {
    Adventure,
    RankTest,
    Colosseum,
    HighEndTeams,
}

impl Defeat {
    fn for_encounter(class: Option<&str>, high_end: bool, quest: bool) -> Option<Self> {
        if high_end {
            return Some(Self::HighEndTeams);
        }
        match class {
            None | Some("MultiplayerEncounter") => None,
            Some("ArenaEncounter") => Some(Self::RankTest),
            Some("TournamentEncounter") if !quest => Some(Self::Colosseum),
            _ => Some(Self::Adventure),
        }
    }

    fn save_key(self) -> &'static str {
        // Keep the keys written by the original Roguelike-only implementation.
        DEFEAT_KEYS[self as usize]
    }
}

struct ActiveBattle {
    battle: id,
    encounter: id,
    defeat: Defeat,
    tile: Option<String>,
    highest_hit: u32,
    action: Option<AbilityKnockouts>,
    knockouts: u32,
    previously_unlocked: u32,
    opponent: Option<&'static str>,
    party_lost: bool,
    boss: bool,
    finished: bool,
}

#[derive(Default)]
struct AbilityKnockouts {
    actor: id,
    environment: id,
    victims: [u32; 3],
    count: usize,
}

impl AbilityKnockouts {
    fn record(&mut self, victim: u32) -> u32 {
        if self.count < self.victims.len() && !self.victims[..self.count].contains(&victim) {
            self.victims[self.count] = victim;
            self.count += 1;
        }
        self.count as u32
    }

    fn credited_to(&self, actor: id, environment: id) -> bool {
        self.actor == actor && self.environment == environment
    }
}

#[derive(Default)]
pub(super) struct State {
    active: Option<ActiveBattle>,
}

fn wild_tile(env: &mut Environment, encounter: id, quest: id) -> Option<String> {
    // WorldEncounter retains its PointOfInterest at offset 60, also used by Roguelike.
    let poi = id::from_bits(hunter_battle_ai::ivar(env, encounter, 60));
    let fixed: bool = msg![env; encounter fixedEncounter];
    if fixed || quest != nil {
        return None;
    }
    // The display name is shared by many tiles (for example "Road"). The
    // world uses instanceName to return to this particular POI after combat.
    let instance: id = msg![env; poi instanceName];
    if instance == nil {
        return None;
    }
    let tile = to_rust_string(env, instance);
    tile_coordinates(&tile)?;
    Some(tile.into_owned())
}

pub(super) fn read_statistics(env: &mut Environment, save: id) -> Option<Statistics> {
    let key = get_static_str(env, STATISTICS_KEY);
    let prior: id = msg![env; save propertyValueForKey:key];
    if prior == nil {
        return Some(Statistics::default());
    }
    let string = env.objc.get_known_class("NSString", &mut env.mem);
    let is_string: bool = msg![env; prior isKindOfClass:string];
    is_string.then(|| Statistics::decode(&to_rust_string(env, prior))).flatten()
}

pub(super) fn read_counter(env: &mut Environment, save: id, key: &'static str) -> u32 {
    let key = get_static_str(env, key);
    let value: id = msg![env; save propertyValueForKey:key];
    let count: u32 = msg![env; value unsignedIntValue];
    count
}

fn update_statistics(env: &mut Environment, change: impl FnOnce(&mut Statistics) -> bool) -> bool {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil {
        return false;
    }
    let Some(mut stats) = read_statistics(env, save) else {
        return false;
    };
    if !change(&mut stats) {
        return false;
    }
    let Ok(data) = serde_json::to_string(&stats) else {
        return false;
    };
    let value = from_rust_string(env, data);
    let key = get_static_str(env, STATISTICS_KEY);
    () = msg![env; save setPropertyValue:value forKey:key];
    () = msg![env; value release];
    true
}

pub(super) fn observe(env: &mut Environment, receiver: id, imp: GuestFunction) {
    let address = imp.addr_with_thumb_bit();
    if matches!(address, ABILITY_START | ABILITY_CLEAR | LIVING_DIED)
        && env.options.zalibas_expansion
        && env.objc.hunter_defeats.active.as_ref().is_some_and(|active| !active.finished)
    {
        let regs = *env.cpu.regs();
        let flags = env.cpu.cpsr();
        match address {
            ABILITY_START => start_ability(env, receiver, id::from_bits(regs[2])),
            ABILITY_CLEAR => {
                let active = env.objc.hunter_defeats.active.as_mut().unwrap();
                if active.action.as_ref().is_some_and(|action| action.actor == receiver) {
                    active.action = None;
                }
            }
            LIVING_DIED => {
                observe_party_loss(env, receiver);
                observe_knockout(env, receiver, id::from_bits(regs[3]), id::from_bits(regs[2]));
            }
            _ => unreachable!(),
        }
        *env.cpu.regs_mut() = regs;
        env.cpu.set_cpsr(flags);
        return;
    }
    if address == ADJUST_HP && env.options.zalibas_expansion {
        let regs = *env.cpu.regs();
        if regs[Cpu::LR] == AFTER_HIT_ADJUST
            && (regs[2] as i32) < 0
            && env.objc.hunter_defeats.active.as_ref().is_some_and(|active| !active.finished)
        {
            let flags = env.cpu.cpsr();
            observe_hit(env, receiver, regs[2] as i32, regs[Cpu::SP]);
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
        }
        return;
    }
    if !matches!(
        address,
        BATTLE_START | ENCOUNTER_DEALLOC | ENCOUNTER_WIN | ENCOUNTER_RETREAT
            | ENCOUNTER_ABORT | ENCOUNTER_LOSS | DUNGEON_LOSS
    ) {
        return;
    }
    if address != BATTLE_START
        && !env.objc.hunter_defeats.active.as_ref().is_some_and(|battle| battle.encounter == receiver)
    {
        return;
    }
    if !hunter_battle_ai::compatible(env) {
        return;
    }

    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    match address {
        BATTLE_START => begin(env, receiver),
        ENCOUNTER_DEALLOC => {
            super::expedition_challenges::clear(env, receiver);
            env.objc.hunter_defeats.active = None;
        }
        ENCOUNTER_WIN => finish(env, Some(Outcome::Win)),
        ENCOUNTER_RETREAT => finish(env, Some(Outcome::Retreat)),
        ENCOUNTER_ABORT => finish(env, None),
        ENCOUNTER_LOSS | DUNGEON_LOSS => finish(env, Some(Outcome::Defeat)),
        _ => unreachable!()
    }
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
}

fn begin(env: &mut Environment, battle: id) {
    let encounter: id = msg![env; battle encounter];
    if hunter_additional_arena::practice(env, encounter) {
        env.objc.hunter_defeats.active = None;
        return;
    }
    if env.objc.hunter_defeats.active.as_ref().is_some_and(|active| {
        active.battle == battle && active.encounter == encounter
    }) {
        return;
    }
    let quest: id = msg![env; battle questKey];
    let class = hunter_battle_ai::class_name(env, encounter);
    let overworld = class == Some("WorldEncounter");
    let high_end = hunter_additional_arena::is_current(env, encounter);
    let opponent = hunter_additional_arena::opponent(env, encounter);
    env.objc.hunter_defeats.active = Defeat::for_encounter(class, high_end, quest != nil)
        .map(|defeat| {
            let previously_unlocked = if env.options.zalibas_expansion {
                unlocked_achievements(env)
            } else {
                0
            };
            let boss = env.options.zalibas_expansion && quest != nil
                && last_stand_boss(&to_rust_string(env, quest));
            let tile = overworld.then(|| wild_tile(env, encounter, quest)).flatten()
                .filter(|tile| update_statistics(env, |stats| stats.start(tile)));
            if env.options.capture_frames {
                if let Some(tile) = &tile {
                    log!("Hunter Island statistics: encounter started at {tile}");
                }
            }
            ActiveBattle { battle, encounter, defeat, tile, highest_hit: 0,
                action: None, knockouts: 0, previously_unlocked, opponent, party_lost: false, boss, finished: false }
        });
}

fn start_ability(env: &mut Environment, actor: id, environment: id) {
    let battle = env.objc.hunter_defeats.active.as_ref().unwrap().battle;
    let ability: id = msg![env; actor queuedAbility];
    let player_action = ability != nil && environment != nil
        && super::expedition_register::team_number(env, battle, actor) == Some(0);
    if let Some(active) = env.objc.hunter_defeats.active.as_mut() {
        active.action = player_action.then_some(AbilityKnockouts {
            actor, environment, ..AbilityKnockouts::default()
        });
    }
}

fn observe_knockout(env: &mut Environment, victim: id, source: id, environment: id) {
    let active = env.objc.hunter_defeats.active.as_ref().unwrap();
    if !active.action.as_ref().is_some_and(|action| action.credited_to(source, environment)) {
        return;
    }
    let battle = active.battle;
    if super::expedition_register::team_number(env, battle, victim) != Some(1) {
        return;
    }
    let victim_id: u32 = msg![env; victim uniqueID];
    let Some(active) = env.objc.hunter_defeats.active.as_mut() else { return };
    if let Some(action) = &mut active.action {
        let count = action.record(victim_id);
        if count > active.knockouts && env.options.capture_frames {
            log!("Expansion statistics: one ability defeated {count} enemies");
        }
        active.knockouts = active.knockouts.max(count);
    }
}

fn observe_party_loss(env: &mut Environment, victim: id) {
    let active = env.objc.hunter_defeats.active.as_ref().unwrap();
    if active.opponent.is_none() || active.party_lost {
        return;
    }
    let battle = active.battle;
    let teams: id = msg![env; battle teams];
    let party: id = msg![env; teams firstObject];
    let summon: id = msg![env; party summon];
    if victim == summon {
        return;
    }
    let reserves: id = msg![env; party replacements];
    let in_reserve: bool = msg![env; reserves containsObject:victim];
    if in_reserve || expedition_register::team_number(env, battle, victim) == Some(0) {
        if let Some(active) = env.objc.hunter_defeats.active.as_mut() {
            active.party_lost = true;
        }
    }
}

fn unlocked_achievements(env: &mut Environment) -> u32 {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let stats = read_statistics(env, save).unwrap_or_default();
    let highest_hit = read_counter(env, save, HIGHEST_HIT_KEY);
    let knockouts = read_counter(env, save, MOST_KNOCKOUTS_KEY);
    let expansion = expedition_progress::read(env, save).unwrap_or_default();
    stats.field_unlocked(highest_hit, knockouts, &expansion)
}

fn last_stand_boss(quest: &str) -> bool {
    matches!(quest, "Priory.DefeatTiamat" | expedition_register::CRYOWYRM_QUEST)
}

fn last_stand(boss: bool, victory: bool, survivor: impl FnOnce() -> Option<(i32, i32)>) -> bool {
    boss && victory && survivor().is_some_and(|(hp, max)| hp > 0 && hp < max)
}

// A party can expose the same member through both lists during a switch.
// Query health only for distinct, non-summoned monsters. Stop at a second survivor.
fn observe_survivor(
    survivor: &mut Option<(id, i32)>,
    member: id,
    summon: id,
    health: impl FnOnce() -> (i32, bool),
) -> Option<()> {
    if member != nil && member != summon && !survivor.is_some_and(|(who, _)| who == member) {
        let (hp, dead) = health();
        if !dead && hp > 0 {
            if survivor.is_some() {
                return None;
            }
            *survivor = Some((member, hp));
        }
    }
    Some(())
}

fn sole_survivor_hp(env: &mut Environment, battle: id) -> Option<(i32, i32)> {
    let teams: id = msg![env; battle teams];
    let party: id = msg![env; teams firstObject];
    let active: id = msg![env; party monsterMembers];
    let reserves: id = msg![env; party replacements];
    let summon: id = msg![env; party summon];
    let mut survivor = None;
    for roster in [active, reserves] {
        let count: u32 = msg![env; roster count];
        for index in 0..count {
            let member: id = msg![env; roster objectAtIndex:index];
            observe_survivor(&mut survivor, member, summon, || {
                (msg![env; member hp], msg![env; member dead])
            })?;
        }
    }
    let (survivor, hp) = survivor?;
    let max: i32 = msg![env; survivor valueForCachedStat:0i32];
    Some((hp, max))
}

fn inflicted_hp_loss(hp: i32, delta: i32) -> u32 {
    hp.max(0).min(delta.saturating_neg().max(0)) as u32
}

fn observe_hit(env: &mut Environment, target: id, delta: i32, stack: u32) {
    let Some(source) = env.mem.get_bytes_fallible(Ptr::from_bits(stack), 4) else { return };
    let source = id::from_bits(u32::from_le_bytes(source.try_into().unwrap()));
    let battle = env.objc.hunter_defeats.active.as_ref().unwrap().battle;
    let hp: i32 = msg![env; target hp];
    let amount = inflicted_hp_loss(hp, delta);
    if amount == 0
        || super::expedition_register::team_number(env, battle, source) != Some(0)
        || super::expedition_register::team_number(env, battle, target) != Some(1)
    {
        return;
    }
    let Some(active) = env.objc.hunter_defeats.active.as_mut() else { return };
    active.highest_hit = active.highest_hit.max(amount);
}

fn record_best(env: &mut Environment, property: &'static str, amount: u32) -> bool {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if amount == 0 || save == nil || amount <= read_counter(env, save, property) {
        return false;
    }
    let key = get_static_str(env, property);
    let value: id = msg_class![env; NSNumber numberWithUnsignedInt:amount];
    () = msg![env; save setPropertyValue:value forKey:key];
    true
}

fn finish(env: &mut Environment, outcome: Option<Outcome>) {
    let Some(active) = env.objc.hunter_defeats.active.as_mut() else { return };
    // Dungeon loss calls the base method for the same battle.
    if std::mem::replace(&mut active.finished, true) {
        return;
    }
    let defeat = active.defeat;
    let encounter = active.encounter;
    let battle = active.battle;
    let boss = active.boss;
    let previously_unlocked = active.previously_unlocked;
    let opponent = active.opponent;
    let party_lost = active.party_lost;
    let highest_hit = active.highest_hit;
    let knockouts = active.knockouts;
    let tile = active.tile.take();
    if let (Some(tile), Some(outcome)) = (tile, outcome) {
        update_statistics(env, |stats| stats.finish(&tile, outcome));
    }
    if env.options.zalibas_expansion && outcome.is_some() {
        let new_hit_record = record_best(env, HIGHEST_HIT_KEY, highest_hit);
        if new_hit_record && env.options.capture_frames {
            log!("Hunter Island statistics: new single-hit record {highest_hit} HP");
        }
        let new_knockout_record = record_best(env, MOST_KNOCKOUTS_KEY, knockouts);
        let victory = matches!(outcome, Some(Outcome::Win));
        let perfect_escort = victory && expedition_register::perfect_convoy();
        let rewarded = opponent.is_some_and(|team| super::expedition_reward_menu::arena_result(env, team, victory));
        let challenge_changed = update_challenges(env, opponent, victory, !party_lost, perfect_escort);
        let unlocked = unlocked_achievements(env) & !previously_unlocked;
        expedition_statistics::queue_unlocks(env, unlocked);
        if (new_hit_record || new_knockout_record || challenge_changed || rewarded) && !matches!(outcome, Some(Outcome::Defeat)) {
            // Repeatable arena fights can skip the guest's usual save.
            let save: id = msg_class![env; UserSavedData sharedInstance];
            () = msg![env; save safeSaveToFile];
        }
        if last_stand(boss, victory, || sole_survivor_hp(env, battle)) {
            expedition_statistics::queue_last_stand(env);
        }
    } else if env.options.zalibas_expansion && opponent.is_some() {
        let rewarded = opponent.is_some_and(|team| super::expedition_reward_menu::arena_result(env, team, false));
        if update_challenges(env, opponent, false, false, false) || rewarded {
            let save: id = msg_class![env; UserSavedData sharedInstance];
            () = msg![env; save safeSaveToFile];
        }
    }
    if env.options.hunter_roguelike && matches!(outcome, Some(Outcome::Win | Outcome::Defeat)) {
        super::hunter_roguelike::resolve_rescue(env, battle, matches!(outcome, Some(Outcome::Win)));
    }
    if matches!(outcome, Some(Outcome::Defeat)) {
        increment(env, defeat);
    }
    super::expedition_challenges::clear(env, encounter);
}

fn update_challenges(env: &mut Environment, opponent: Option<&str>, victory: bool, clean: bool, convoy: bool) -> bool {
    if opponent.is_none() && !convoy {
        return false;
    }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil {
        return false;
    }
    let Some(mut progress) = expedition_progress::read(env, save) else { return false };
    let mut changed = false;
    if let Some(opponent) = opponent {
        changed |= progress.arena_result(opponent, victory, clean);
        if victory && env.options.capture_frames {
            log!("Expansion challenges: won against {opponent}, best distinct streak {}, clean victory {clean}", progress.arena_best);
        }
    }
    if convoy && !progress.convoy {
        progress.convoy = true;
        changed = true;
    }
    changed && expedition_progress::write(env, save, &progress)
}

fn increment(env: &mut Environment, kind: Defeat) {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil {
        return;
    }
    let key = get_static_str(env, kind.save_key());
    let count = read_counter(env, save, kind.save_key());
    let count = count.saturating_add(1);
    let value: id = msg_class![env; NSNumber numberWithUnsignedInt:count];
    () = msg![env; save setPropertyValue:value forKey:key];
    () = msg![env; save safeSaveToFile];
    if env.options.capture_frames {
        log!("Hunter Island defeat: {kind:?}, total {count}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_stand_counts_reserves_and_ignores_duplicates_summons_and_dead_members() {
        let summon = id::from_bits(4);
        let living = id::from_bits(8);
        let reserve = id::from_bits(12);
        for first in [living, reserve] {
            let mut found = None;
            for skipped in [summon, nil] {
                assert!(observe_survivor(&mut found, skipped, summon, || panic!()).is_some());
            }
            for health in [(0, false), (-2, false), (1, true)] {
                assert!(observe_survivor(&mut found, living, summon, || health).is_some());
                assert!(found.is_none());
            }
            assert!(observe_survivor(&mut found, first, summon, || (3, false)).is_some());
            assert!(observe_survivor(&mut found, first, summon, || panic!()).is_some());
            assert_eq!(found, Some((first, 3)));
            let other = if first == reserve { living } else { reserve };
            assert!(observe_survivor(&mut found, other, summon, || (1, false)).is_none());
        }
        assert!(!last_stand(false, true, || panic!()));
        assert!(!last_stand(true, false, || panic!()));
    }

    #[test]
    fn last_stand_needs_a_boss_victory_and_one_injured_survivor() {
        for (quest, boss) in [("Priory.DefeatTiamat", true), ("Expedition.HiEwigeseis3", true),
                              ("Expedition.HiEwigeseis2", false), ("", false)] {
            assert_eq!(last_stand_boss(quest), boss);
            for win in [false, true] {
                for (survivor, injured) in [(Some((1, 200)), true), (Some((200, 200)), false),
                                           (Some((0, 200)), false), (None, false)] {
                    assert_eq!(last_stand(last_stand_boss(quest), win, || survivor), boss && win && injured);
                }
            }
        }
    }

    #[test]
    fn one_action_counts_distinct_defeated_targets() {
        let mut action = AbilityKnockouts::default();
        assert_eq!(action.record(6), 1);
        assert_eq!(action.record(6), 1);
        assert_eq!(action.record(3), 2);
        assert_eq!(action.record(8), 3);
        assert_eq!(action.record(9), 3);
        assert_eq!(AbilityKnockouts::default().record(9), 1);
    }

    #[test]
    fn single_hit_counts_actual_hp_lost_and_caps_overkill() {
        assert_eq!(inflicted_hp_loss(600, -500), 500);
        assert_eq!(inflicted_hp_loss(40, -500), 40);
        assert_eq!(inflicted_hp_loss(40, 20), 0);
        assert_eq!(inflicted_hp_loss(0, -500), 0);
    }

    #[test]
    fn defeat_categories_follow_battle_context() {
        for class in ["WorldEncounter", "DungeonEncounter", "TownEncounter"] {
            assert_eq!(Defeat::for_encounter(Some(class), false, true), Some(Defeat::Adventure));
        }
        assert_eq!(Defeat::for_encounter(Some("ArenaEncounter"), false, false), Some(Defeat::RankTest));
        assert_eq!(Defeat::for_encounter(Some("TournamentEncounter"), false, false), Some(Defeat::Colosseum));
        assert_eq!(Defeat::for_encounter(Some("TournamentEncounter"), false, true), Some(Defeat::Adventure));
        assert_eq!(Defeat::for_encounter(Some("TownEncounter"), true, false), Some(Defeat::HighEndTeams));
        assert_eq!(Defeat::for_encounter(Some("MultiplayerEncounter"), false, false), None);
    }
}
