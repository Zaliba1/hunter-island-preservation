// SPDX-License-Identifier: MPL-2.0
//! Bounded assistance after a story boss defeat. Only the two native price
//! reads in HICaptureChoiceNode see a temporary zero-cost basic card.
use super::{hunter_battle_ai, id, msg, msg_class, nil, objects, progression};
use crate::cpu::Cpu;
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::mem::ConstPtr;
use crate::Environment;

const KEY: &str = "Roguelike.EmergencyCaptures.v1";
const LIMIT: u32 = 10;
const BASIC_PRICE: u32 = 150;
const CARD_PRICES: u32 = 0xd3ec9;
const DISPLAY_RETURN: u32 = 0x1a271f;
const CHECKOUT_RETURN: u32 = 0x1a2e5f;
const CAPTURE_BUTTON: u32 = 0x1a2d81;
const BUILD_WORLD: u32 = 0xc4f3d;
const WORLD_RETURN: u32 = 0x137bbf;

#[derive(Default)]
pub(super) struct Rescue {
    repeat_encounter: Option<id>,
    field_battle: Option<id>,
    boss: Option<(id, u32)>,
    pending: Option<id>,
    reading_prices: bool,
    pub(super) training: Option<u32>,
}

// Each listed scene belongs to a single story boss. The first, scripted
// Dahag encounter (34) is intentionally excluded.
fn boss_stage(stage: u32) -> bool {
    matches!(stage, 21 | 33 | 41 | 53 | 66 | 76 | 80)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Allowance {
    stage: u32,
    used: u32,
}

impl Allowance {
    fn decode(value: u32) -> Option<Self> {
        let (stage, used) = (value / 100, value % 100);
        (boss_stage(stage) && used <= LIMIT).then_some(Self { stage, used })
    }

    fn eligible(self, stage: u32, silver: u32, stars: u32, half: bool) -> bool {
        self.stage == stage && self.used < LIMIT && silver < BASIC_PRICE
            && (stars < 6 || (stars == 6 && !half))
    }

    fn caught(self) -> Option<Self> {
        (self.used < LIMIT).then_some(Self { used: self.used + 1, ..self })
    }
}

fn read(env: &mut Environment, save: id) -> Option<Allowance> {
    let key = get_static_str(env, KEY);
    let value: id = msg![env; save propertyValueForKey:key];
    if value == nil { return None; }
    let class = env.objc.get_known_class("NSNumber", &mut env.mem);
    let number: bool = msg![env; value isKindOfClass:class];
    if !number { return None; }
    Allowance::decode(msg![env; value unsignedIntValue])
}

fn write(env: &mut Environment, save: id, allowance: Allowance) {
    let key = get_static_str(env, KEY);
    let packed = allowance.stage * 100 + allowance.used;
    let value: id = msg_class![env; NSNumber numberWithUnsignedInt:packed];
    () = msg![env; save setPropertyValue:value forKey:key];
    if env.options.capture_frames {
        log!("Hunter Roguelike rescue: plot {}, {} catches left", allowance.stage, LIMIT - allowance.used);
    }
}

pub(super) fn after(env: &mut Environment, receiver: id, address: u32) {
    let regs = env.cpu.regs();
    if address == BUILD_WORLD && regs[Cpu::LR] == WORLD_RETURN {
        // POINode passes repeatVisit in r6 as forcedBattle. Track the actual
        // returned encounter, never a global flag for the next random fight.
        let encounter = id::from_bits(regs[0]);
        env.objc.hunter_roguelike.rescue.repeat_encounter =
            (regs[6] == 1 && encounter != nil).then_some(encounter);
    } else if address == super::ENCOUNTER_DEALLOC
        && env.objc.hunter_roguelike.rescue.repeat_encounter == Some(receiver) {
        env.objc.hunter_roguelike.rescue.repeat_encounter = None;
    }
}

pub(super) fn begin(env: &mut Environment, battle: id, encounter: id, field: bool) {
    let state = &mut env.objc.hunter_roguelike.rescue;
    let repeated = state.repeat_encounter.take() == Some(encounter);
    state.field_battle = field.then_some(battle);
    state.pending = None;
    state.boss = None;
    state.training = None;
    if field && repeated {
        let save: id = msg_class![env; UserSavedData sharedInstance];
        let plot = progression::plot_level(env, save);
        let cap = plot.saturating_sub(5);
        if cap > 1 {
            env.objc.hunter_roguelike.rescue.training = Some(cap);
            if env.options.capture_frames { log!("Hunter Roguelike training: level cap {cap}"); }
        }
    }
}

pub(super) fn track_boss(env: &mut Environment, battle: id, stage: Option<u32>) {
    if let Some(level) = stage.filter(|&level| boss_stage(level)) {
        env.objc.hunter_roguelike.rescue.boss = Some((battle, level));
    }
}

// Called once per resolved battle, before the existing defeat save. A repeat
// loss never replenishes an allowance, even after the last catch.
pub(in crate::objc) fn finish(env: &mut Environment, battle: id, won: bool) {
    let Some((owner, stage)) = env.objc.hunter_roguelike.rescue.boss.take() else { return };
    if owner != battle { return; }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil { return; }
    let previous = read(env, save);
    if won {
        if previous.is_some_and(|p| p.stage == stage && p.used < LIMIT) {
            write(env, save, Allowance { stage, used: LIMIT });
        }
    } else if previous.is_none_or(|p| p.stage < stage) {
        write(env, save, Allowance { stage, used: 0 });
    }
}

fn free_prices(env: &mut Environment, settings: id, monster: id) -> Option<id> {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let allowance = read(env, save)?;
    let silver: u32 = msg![env; save silverAvailable];
    if silver >= BASIC_PRICE || hunter_battle_ai::class_name(env, monster) != Some("Monster") {
        return None;
    }
    let stars: u32 = msg![env; monster stars];
    let half: bool = msg![env; monster halfStar];
    if !allowance.eligible(progression::plot_level(env, save), silver, stars, half) {
        return None;
    }
    let prices: id = msg![env; settings cardPrices];
    let cards = objects(env, prices);
    let &[first, second, gold] = cards.as_slice() else { return None };
    let price: u32 = msg![env; first amount];
    let kind: u32 = msg![env; first type];
    if price != BASIC_PRICE || kind == 1 { return None; }
    let zero: id = msg_class![env; CurrencyAmount currencyWithType:kind amount:0u32];
    if zero == nil { return None; }
    let result: id = msg_class![env; NSMutableArray array];
    for card in [zero, second, gold] { () = msg![env; result addObject:card]; }
    Some(result)
}

pub(super) fn before(env: &mut Environment, receiver: id, address: u32) -> bool {
    if address == CAPTURE_BUTTON {
        env.objc.hunter_roguelike.rescue.pending = None;
    }
    if address != CARD_PRICES || env.objc.hunter_roguelike.rescue.field_battle.is_none()
        || env.objc.hunter_roguelike.rescue.reading_prices {
        return false;
    }
    let regs = *env.cpu.regs();
    let checkout = match regs[Cpu::LR] {
        DISPLAY_RETURN => false,
        CHECKOUT_RETURN => true,
        _ => return false,
    };
    // 2.02 ARMv7: init keeps the card level at SP+0x100 and self at
    // SP+0xe0. capture: keeps them in r4 and r8, after checking inventory.
    let slot = if checkout { regs[4] } else { env.mem.read(ConstPtr::from_bits(regs[Cpu::SP] + 0x100)) };
    if slot != 1 { return false; }
    let node = if checkout { id::from_bits(regs[8]) } else {
        env.mem.read(ConstPtr::from_bits(regs[Cpu::SP] + 0xe0))
    };
    let flags = env.cpu.cpsr();
    env.objc.hunter_roguelike.rescue.reading_prices = true;
    let monster: id = msg![env; node targetMonster];
    let prices = free_prices(env, receiver, monster);
    env.objc.hunter_roguelike.rescue.reading_prices = false;
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
    let Some(prices) = prices else { return false };
    if checkout { env.objc.hunter_roguelike.rescue.pending = Some(monster); }
    if env.options.capture_frames { log!("Hunter Roguelike emergency card: 0 silver, checkout={checkout}"); }
    env.cpu.regs_mut()[0] = prices.to_bits();
    true
}

pub(super) fn caught(env: &mut Environment, battle: id, monster: id) {
    let state = &mut env.objc.hunter_roguelike.rescue;
    if state.pending.take() != Some(monster) || state.field_battle != Some(battle) { return; }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if let Some(next) = read(env, save).and_then(Allowance::caught) {
        write(env, save, next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_current_story_boss_unlocks_an_ordinary_free_card() {
        let a = Allowance::decode(7600).unwrap();
        assert!(a.eligible(76, 149, 6, false));
        assert!(!a.eligible(76, 150, 6, false));
        assert!(!a.eligible(76, 0, 6, true));
        assert!(!a.eligible(76, 0, 7, false));
        assert!(!a.eligible(78, 0, 1, false));
        for n in [0, 3400, 7800, 8011, u32::MAX] { assert!(Allowance::decode(n).is_none()); }
    }

    #[test]
    fn last_success_exhausts_the_saved_budget() {
        let last = Allowance::decode(8009).unwrap();
        assert!(last.eligible(80, 0, 2, true));
        let done = last.caught().unwrap();
        assert_eq!(Allowance::decode(8010), Some(done));
        assert!(!done.eligible(80, 0, 2, false));
        assert_eq!(done.caught(), None);
    }
}
