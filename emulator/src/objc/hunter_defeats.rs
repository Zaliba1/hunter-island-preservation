// SPDX-License-Identifier: MPL-2.0
//! Local defeat totals in the game's own Hunter Island 2.02 save properties.

use super::{hunter_additional_arena, hunter_battle_ai, id, msg, msg_class, nil};
use crate::abi::GuestFunction;
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::Environment;

const BATTLE_START: u32 = 0x82a01;
const ENCOUNTER_DEALLOC: u32 = 0x964fd;
const ENCOUNTER_LOSS: u32 = 0x97185;
const DUNGEON_LOSS: u32 = 0x95995;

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
        match self {
            Self::Adventure => "Roguelike.Defeats.Adventure",
            Self::RankTest => "Roguelike.Defeats.RankTest",
            Self::Colosseum => "Roguelike.Defeats.Colosseum",
            Self::HighEndTeams => "Roguelike.Defeats.HighEndTeams",
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    active: Option<(id, Defeat)>,
}

pub(super) fn observe(env: &mut Environment, receiver: id, imp: GuestFunction) {
    let address = imp.addr_with_thumb_bit();
    if !matches!(address, BATTLE_START | ENCOUNTER_DEALLOC | ENCOUNTER_LOSS | DUNGEON_LOSS) {
        return;
    }
    if address != BATTLE_START && !env.objc.hunter_defeats.active.is_some_and(|(encounter, _)| encounter == receiver) {
        return;
    }
    if !hunter_battle_ai::compatible(env) {
        return;
    }

    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    match address {
        BATTLE_START => {
            let encounter: id = msg![env; receiver encounter];
            let quest: id = msg![env; receiver questKey];
            let class = hunter_battle_ai::class_name(env, encounter);
            let high_end = hunter_additional_arena::is_current(env, encounter);
            env.objc.hunter_defeats.active = Defeat::for_encounter(class, high_end, quest != nil)
                .map(|kind| (encounter, kind));
        }
        ENCOUNTER_DEALLOC => env.objc.hunter_defeats.active = None,
        ENCOUNTER_LOSS | DUNGEON_LOSS => {
            // Dungeon loss calls the base method recursively for the same battle.
            let (_, kind) = env.objc.hunter_defeats.active.take().unwrap();
            increment(env, kind);
        }
        _ => unreachable!(),
    }
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
}

fn increment(env: &mut Environment, kind: Defeat) {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil {
        return;
    }
    let key = get_static_str(env, kind.save_key());
    let prior: id = msg![env; save propertyValueForKey:key];
    let count: u32 = msg![env; prior unsignedIntValue];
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
