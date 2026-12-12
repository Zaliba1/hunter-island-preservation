// SPDX-License-Identifier: MPL-2.0
//! Hunter Island 2.02 gameplay rules. IMPs, call sites and ivars are for the
//! ARMv7 image checked by the resource overlay before the game is launched.
#[path = "hunter_roguelike_silver.rs"]
mod dungeon_silver;
#[path = "hunter_roguelike_progression.rs"]
mod progression;
pub(super) use progression::visible_capture_floor;
#[path = "hunter_roguelike_rescue.rs"]
mod rescue;
pub(super) use rescue::finish as resolve_rescue;
#[path = "hunter_battle_xp.rs"]
mod battle_xp;

use super::{expedition_register, hunter_battle_ai, hunter_additional_arena, id, msg, msg_class, nil, release, retain};
use crate::abi::GuestFunction;
use crate::cpu::Cpu;
use crate::expansion::roguelike_bonus;
use crate::frameworks::foundation::ns_string::{get_static_str, to_rust_string};
use crate::libc::stdlib::arc4random;
use crate::mem::{ConstPtr, Ptr};
use crate::Environment;
use std::collections::{BTreeMap, HashSet};

const BATTLE_START: u32 = 0x82a01;
const MAP_SET_POI: u32 = 0x13a5c9;
const AWARD_BATTLE_XP: u32 = 0x16ec89;
const MONSTER_XP_AWARD: u32 = 0xbc87d;
const AWARD_XP: u32 = 0xb3dd9;
const XP_POPUP: u32 = 0xd1e25;
const CAPTURED: u32 = 0x849d1;
const ADD_SPIRIT_XP: u32 = 0xdfe81;
const ADD_SILVER: u32 = 0xe0565;
const SILVER_AMOUNT: u32 = 0xb2925;
const SILVER_AMOUNT_IVAR: u32 = 156;
const CAPTURE_STATUS: u32 = 0xbc045;
const CAPTURE_CHANCE: u32 = 0xbc3cd;
const WORLD_VICTORY: u32 = 0x9bc91;
const TOWN_VICTORY: u32 = 0x17f80d;
const DUNGEON_VICTORY: u32 = 0x95d39;
const DUNGEON_ROOM_IVAR: u32 = 60;
const ROOM_ENTER_LOGIC: u32 = 0x132a8d;
const SHOW_LOOT: u32 = 0x108919;
const ROOM_LOOT_RETURN: u32 = 0x132d2f;
const BUILD_ENCOUNTER_DATA: u32 = 0x8c265;
const DUNGEON_ENCOUNTER_DATA_RETURN: u32 = 0x90c77;
const START_BATTLE_EVENT_DATA_RETURN: u32 = 0x1800b3;
const SCENE_WITH_ENCOUNTER: u32 = 0x16d511;
const START_BATTLE_EVENT_SCENE_RETURN: u32 = 0x180507;
const DELAYED_BATTLE_EVENT_SCENE_RETURN: u32 = 0x1805ad;
const ENCOUNTER_DEALLOC: u32 = 0x964fd;
const HAS_RECIPE: u32 = 0xdf4c9;
const RECIPE_COUNT: u32 = 0xdf489;
const UNSCHEDULE_UPDATE: u32 = 0x432a9;
const EGG_WHEEL_STOP_CALL: u32 = 0x140fc1;
const EGG_WHEEL_INIT: u32 = 0x13ed91;
const EGG_SLOT_DISPLAY: u32 = 0x1bdef5;
const EGG_PREVIEW_DISPLAY_CALL: u32 = 0x13ff6d;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Rewards {
    #[default]
    Normal,
    Wild,
    Story,
}

impl Rewards {
    fn multiplier(self) -> u32 {
        match self {
            Self::Normal => 1,
            Self::Wild => 0,
            Self::Story => 2,
        }
    }

    fn raw_silver(self, native: u32) -> u32 {
        native.saturating_mul(self.multiplier())
    }
}

pub(super) fn reduced_reward(amount: u32, multiplier: u32) -> u32 {
    ((u64::from(amount) * u64::from(multiplier) * 4) / 5).min(u64::from(u32::MAX)) as u32
}

fn battle_rewards(habitat: bool, normal: bool, scripted: bool) -> Rewards {
    if habitat {
        Rewards::Wild
    } else if normal {
        Rewards::Normal
    } else if scripted {
        Rewards::Story
    } else {
        Rewards::Wild
    }
}

fn uses_regional_bonus(scripted: bool, habitat: bool, custom_arena: bool) -> bool {
    scripted && !habitat && !custom_arena
}

#[derive(Default)]
pub(super) struct State {
    regions: Option<BTreeMap<String, u8>>,
    map_bonus: u8,
    rewards: Rewards,
    experience: battle_xp::BattleExperience,
    rescue: rescue::Rescue,
    tutorial_battle: Option<id>,
    wild_victory_room: Option<id>,
    opening_wild_victory_room: bool,
    habitat_encounters: HashSet<id>,
    dungeon_treasure_rooms: Option<Vec<id>>,
    preview_wheel: Option<id>,
    preview_cards: Vec<(id, id)>,
}

fn bonus_at(env: &mut Environment, point: id) -> Option<u8> {
    if point == nil { return None; }
    let point = to_rust_string(env, point);
    if env.objc.hunter_roguelike.regions.is_none() {
        let path = env.bundle.bundle_path().join(crate::expansion::ROGUELIKE_REGIONS);
        let map = env.fs.read(path).ok().and_then(|raw| serde_json::from_slice(&raw).ok());
        env.objc.hunter_roguelike.regions = Some(map.unwrap_or_default());
    }
    roguelike_bonus(env.objc.hunter_roguelike.regions.as_ref().unwrap(), &point)
}

fn objects(env: &mut Environment, array: id) -> Vec<id> {
    let count: u32 = msg![env; array count];
    (0..count).map(|i| msg![env; array objectAtIndex:i]).collect()
}

fn prepare_battle(env: &mut Environment, battle: id) {
    env.objc.hunter_roguelike.wild_victory_room = None;
    let encounter: id = msg![env; battle encounter];
    let quest: id = msg![env; battle questKey];
    let class = hunter_battle_ai::class_name(env, encounter);
    let ordinary_arena = matches!(class, Some("ArenaEncounter" | "TournamentEncounter"));
    let world = class == Some("WorldEncounter");
    let dungeon = class == Some("DungeonEncounter");
    let town = matches!(class, Some("TownEncounter" | "TournamentEncounter" | "ArenaEncounter"));
    let local = !matches!(class, None | Some("MultiplayerEncounter"));
    let custom_arena = hunter_additional_arena::is_current(env, encounter);
    let scripted = local && hunter_battle_ai::scripted_encounter(env, battle, encounter);
    let habitat = env.objc.hunter_roguelike.habitat_encounters.contains(&encounter);
    let normal = !local || (ordinary_arena && quest == nil) || custom_arena;
    let practice = hunter_additional_arena::practice(env, encounter);
    let rewards = if practice { Rewards::Wild } else { battle_rewards(habitat, normal, scripted) };
    env.objc.hunter_roguelike.rewards = rewards;
    let field = world && !scripted && !habitat && !custom_arena && !practice;
    rescue::begin(env, battle, encounter, field);
    let unique: id = msg![env; battle uniqueKey];
    let tutorial = unique != nil && matches!(to_rust_string(env, unique).as_ref(), "FirstCaptureBattle" | "FirstCapture");
    env.objc.hunter_roguelike.tutorial_battle = tutorial.then_some(battle);
    if !uses_regional_bonus(scripted, habitat, custom_arena) {
        if env.options.capture_frames { log!("Hunter Roguelike battle: enemies unchanged, rewards {rewards:?}"); }
        return;
    }

    let stage = progression::record_plot_level(env, encounter, quest);
    if !ordinary_arena { rescue::track_boss(env, battle, stage); }
    if tutorial {
        if env.options.capture_frames { log!("Hunter Roguelike battle: enemies unchanged, rewards {rewards:?}"); }
        return;
    }

    let mut bonus = env.objc.hunter_roguelike.map_bonus.max(1);
    if world {
        // WorldEncounter retains the world at 56 and the POI at 60.
        let poi = id::from_bits(ivar(env, encounter, 60));
        let key: id = msg![env; poi name];
        bonus = bonus_at(env, key).unwrap_or(bonus);
    } else if town {
        let save: id = msg_class![env; UserSavedData sharedInstance];
        let last_town = get_static_str(env, "lastTown");
        let key: id = msg![env; save propertyValueForKey:last_town];
        bonus = bonus_at(env, key).unwrap_or(bonus);
    } else if dungeon {
        let location: id = msg![env; encounter gameLocationRenderable];
        let key: id = msg![env; location instanceName];
        bonus = bonus_at(env, key).unwrap_or(bonus);
    }
    if env.options.zalibas_expansion && quest != nil {
        if let Some(formation) = crate::expansion::balance::formation(&to_rust_string(env, quest)) {
            bonus = formation.regional_bonus(bonus);
        }
    }
    let settings: id = msg_class![env; GameSettings sharedInstance];
    let formula: id = msg![env; settings xpFormula];
    let max: i32 = msg![env; formula maxLevel];
    let teams: id = msg![env; battle teams];
    let enemies: id = msg![env; teams objectAtIndex:1u32];
    let members: id = msg![env; enemies monsterMembers];
    let reserves: id = msg![env; enemies replacements];
    let monsters: HashSet<_> = objects(env, members).into_iter().chain(objects(env, reserves)).collect();
    for &monster in &monsters {
        let jobs: id = msg![env; monster jobs];
        for job in objects(env, jobs) {
            let level: i32 = msg![env; job level];
            for _ in level..max.min(level + i32::from(bonus)) {
                () = msg![env; job increaseLevel];
            }
        }
    }
    if env.options.capture_frames { log!("Hunter Roguelike battle: enemies +{bonus}, rewards {rewards:?}"); }
}

fn tutorial_target(env: &mut Environment, receiver: id) -> bool {
    let Some(tutorial) = env.objc.hunter_roguelike.tutorial_battle else { return false };
    let battle: id = msg_class![env; Battle sharedInstance];
    if battle != tutorial { return false; }
    let team: id = msg![env; battle teamForLiving:receiver];
    let side: i32 = msg![env; team teamNumber];
    side == 1
        && hunter_battle_ai::class_name(env, receiver) == Some("Monster")
        && super::hunter_history::monster_species(env, receiver).as_deref() == Some("Earthcoyote01")
}

fn guarantee_tutorial_capture(env: &mut Environment, receiver: id, address: u32) -> bool {
    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    let allowed = tutorial_target(env, receiver);
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
    if !allowed { return false; }
    if address == CAPTURE_CHANCE && regs[3] != 0 {
        // The native float roll can round up to exactly 1.0 and uses a strict comparison.
        let certain = 1.0_f32.to_bits() + 1;
        env.mem.write(Ptr::from_bits(regs[3]), certain);
        if env.options.capture_frames { log!("Hunter Roguelike tutorial capture: guaranteed"); }
    }
    env.cpu.regs_mut()[0] = 0;
    true
}

fn scaled_loot(env: &mut Environment, items: id, rewards: Rewards) -> id {
    if rewards == Rewards::Normal || items == nil { return items; }
    let silver_class = env.objc.get_known_class("Silver", &mut env.mem);
    let result: id = msg_class![env; NSMutableArray array];
    for item in objects(env, items) {
        let silver: bool = msg![env; item isKindOfClass:silver_class];
        let item = if silver && !dungeon_silver::is_persistent_pickup(env, item) {
            let amount: i32 = ivar(env, item, SILVER_AMOUNT_IVAR);
            let amount = rewards.raw_silver(amount.max(0) as u32).min(i32::MAX as u32) as i32;
            if amount == 0 { continue; }
            msg_class![env; Silver pileOfSilverWithAmount:amount]
        } else { item };
        if item != nil { () = msg![env; result addObject:item]; }
    }
    result
}

fn ivar<T: crate::mem::SafeRead>(env: &Environment, object: id, offset: u32) -> T {
    env.mem.read(ConstPtr::from_bits(object.to_bits() + offset))
}

fn adjust_victory_loot(env: &mut Environment, encounter: id, offset: u32) {
    let slot = Ptr::from_bits(encounter.to_bits() + offset);
    let original: id = env.mem.read(slot);
    let rewards = env.objc.hunter_roguelike.rewards;
    let scaled = scaled_loot(env, original, rewards);
    if scaled != original {
        let kept = retain(env, scaled);
        env.mem.write(slot, kept);
        release(env, original);
    }
}

fn enter_room(env: &mut Environment, node: id, imp: GuestFunction) -> bool {
    let Some(pending) = env.objc.hunter_roguelike.wild_victory_room else { return false };
    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    let room: id = msg![env; node room];
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
    if room != pending { return false; }

    // Guarded loot is opened by the returning room, after battle reward logic.
    // Unrelated room entries and already persisted chest items remain intact.
    env.objc.hunter_roguelike.wild_victory_room = None;
    env.objc.hunter_roguelike.opening_wild_victory_room = true;
    imp.call_without_pushing_stack_frame(env);
    env.objc.hunter_roguelike.opening_wild_victory_room = false;
    true
}

fn adjust_generated_silver(env: &mut Environment, data: id, rewards: Rewards) {
    let monsters: id = msg![env; data monsters];
    let count: u32 = msg![env; monsters count];
    if count == 0 { return; }
    let items: id = msg![env; data items];
    if items == nil { return; }
    let scaled: id = msg_class![env; NSMutableArray array];
    let type_key = get_static_str(env, "type");
    let args_key = get_static_str(env, "arguments");
    let amount_key = get_static_str(env, "amount");
    let silver_name = get_static_str(env, "DestroyOnPickup.Silver");
    for item in objects(env, items) {
        let kind: id = msg![env; item objectForKey:type_key];
        let silver: bool = msg![env; kind isEqualToString:silver_name];
        let item = if !silver { item } else {
            let args: id = msg![env; item objectForKey:args_key];
            let amount: id = msg![env; args objectForKey:amount_key];
            let amount: i32 = msg![env; amount intValue];
            let amount = rewards.raw_silver(amount.max(0) as u32).min(i32::MAX as u32) as i32;
            if amount == 0 { continue; }
            msg_class![env; Silver pileOfSilverCreationDictionaryForAmount:amount]
        };
        () = msg![env; scaled addObject:item];
    }
    () = msg![env; data setItems:scaled];
}

fn is_habitat_event(env: &mut Environment, event: id) -> bool {
    let populator: id = msg![env; event monsterPopulator];
    expedition_register::habitat_configuration(env, populator) != nil
}

fn guide_gold_wheel(env: &mut Environment, wheel: id, frame: u32) -> Option<id> {
    // Cocos2D calls the scheduled update by IMP. Its one unscheduleUpdate
    // message is sent once the wheel has stopped, before the native animation
    // and award are given the provider in r8 and the slot index at SP+0x58.
    let rewarder: id = id::from_bits(ivar(env, wheel, 184));
    if hunter_battle_ai::class_name(env, rewarder) != Some("Egg") { return None; }
    let suffix: id = msg![env; rewarder slotShellSuffix];
    if suffix == nil || to_rust_string(env, suffix) != "_gold" { return None; }
    let name: id = msg![env; rewarder name];
    if name != nil && to_rust_string(env, name).ends_with("MonsterEggStore") { return None; }

    // Native prizeIndex values 0, 1 and 2 populate the three right-hand rows.
    // Each row fades between its candidates. Match whichever card is most
    // visible at the stop moment to its original slot in the shuffled wheel.
    if env.objc.hunter_roguelike.preview_wheel != Some(wheel) { return None; }
    let nodes = id::from_bits(ivar(env, wheel, 180));
    let nodes = objects(env, nodes);
    let mut slots = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let provider: id = msg![env; (*node) userObject];
        slots.insert(provider.to_bits(), index);
    }
    let mut groups = [None; 3];
    let cards = env.objc.hunter_roguelike.preview_cards.clone();
    for (provider, card) in cards {
        let group: i32 = msg![env; provider prizeIndex];
        let Some(best) = groups.get_mut(group as usize) else { continue; };
        let Some(&slot) = slots.get(&provider.to_bits()) else { continue; };
        let opacity = display_opacity(env, card, 0);
        if best.is_none_or(|(prior, _, _)| opacity > prior) {
            *best = Some((opacity, slot, provider));
        }
    }
    let prizes: Vec<_> = groups.into_iter().flatten().collect();
    if prizes.is_empty() { return None; }
    let draw = arc4random(env) as usize % prizes.len();
    let (_, slot, provider) = prizes[draw];
    let position: f64 = ivar(env, wheel, 188);
    let count = nodes.len() as f64;
    let turns = ((position - slot as f64) / count).round().max(1.0);
    env.mem.write(Ptr::from_bits(wheel.to_bits() + 188),
        turns * count + slot as f64 + 0.125);
    env.mem.write(Ptr::from_bits(frame + 0x58), slot as u32);
    if env.options.capture_frames {
        let name: id = msg![env; provider instanceName];
        let names: Vec<_> = prizes.iter().filter_map(|&(_, _, candidate)| {
            let name: id = msg![env; candidate instanceName];
            (name != nil).then(|| to_rust_string(env, name))
        }).collect();
        let name = (name != nil).then(|| to_rust_string(env, name)).unwrap_or_default();
        log!("Hunter Roguelike gold egg: {name} from {:?}", names);
    }
    super::hunter_history::note_source(env, provider, crate::monster_origin::ROGUELIKE_EGG);
    Some(provider)
}

fn display_opacity(env: &mut Environment, node: id, depth: u8) -> u8 {
    if node == nil || depth >= 8 { return 0; }
    let opacity_sel = env.objc.lookup_selector("opacity").unwrap();
    let has_opacity: bool = msg![env; node respondsToSelector:opacity_sel];
    if has_opacity { return msg![env; node opacity]; }
    let children: id = msg![env; node children];
    objects(env, children).into_iter().map(|child| display_opacity(env, child, depth + 1)).max().unwrap_or(0)
}

pub(super) fn suppress_practice_reward(env: &mut Environment, imp: GuestFunction) -> bool {
    if !hunter_additional_arena::practice_active(env) { return false; }
    let lr = env.cpu.regs()[Cpu::LR];
    if imp.addr_with_thumb_bit() == MONSTER_XP_AWARD && lr == 0x16ee73 {
        env.cpu.regs_mut()[0] = 0;
        return true;
    }
    if imp.addr_with_thumb_bit() == AWARD_XP && lr == 0x16f1a7 {
        env.cpu.regs_mut()[2] = 0;
    }
    false
}

pub(super) fn before_guest_call(env: &mut Environment, receiver: id, imp: GuestFunction) -> bool {
    if battle_xp::before(env, receiver, imp.addr_with_thumb_bit()) { return true; }
    if !env.options.hunter_roguelike { return false; }
    if dungeon_silver::before_guest_call(env, receiver, imp) {
        return true;
    }
    let address = imp.addr_with_thumb_bit();
    let regs = *env.cpu.regs();
    let lr = regs[Cpu::LR];
    if rescue::before(env, receiver, address) { return true; }
    let habitat_scene = env.options.zalibas_expansion && address == SCENE_WITH_ENCOUNTER
        && matches!(lr, START_BATTLE_EVENT_SCENE_RETURN | DELAYED_BATTLE_EVENT_SCENE_RETURN);
    if habitat_scene {
        let flags = env.cpu.cpsr();
        // The immediate path keeps the event in r8. The fade callback keeps it in r5.
        let event_register = if lr == START_BATTLE_EVENT_SCENE_RETURN { 8 } else { 5 };
        let encounter = id::from_bits(regs[2]);
        if encounter != nil && is_habitat_event(env, id::from_bits(regs[event_register])) {
            env.objc.hunter_roguelike.habitat_encounters.insert(encounter);
        }
        *env.cpu.regs_mut() = regs;
        env.cpu.set_cpsr(flags);
        return false;
    }
    match address {
        DUNGEON_VICTORY if env.objc.hunter_roguelike.rewards == Rewards::Wild => {
            let room: id = ivar(env, receiver, DUNGEON_ROOM_IVAR);
            env.objc.hunter_roguelike.wild_victory_room = (room != nil).then_some(room);
            return false;
        }
        ROOM_ENTER_LOGIC => return enter_room(env, receiver, imp),
        SHOW_LOOT if lr == ROOM_LOOT_RETURN && env.objc.hunter_roguelike.opening_wild_victory_room => {
            let flags = env.cpu.cpsr();
            let items = scaled_loot(env, id::from_bits(regs[2]), Rewards::Wild);
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            env.cpu.regs_mut()[2] = items.to_bits();
            if env.options.capture_frames { log!("Hunter Roguelike: wild dungeon victory loot filtered"); }
            return false;
        }
        CAPTURE_STATUS | CAPTURE_CHANCE => return guarantee_tutorial_capture(env, receiver, address),
        ADD_SILVER if (regs[2] as i32) > 0 => {
            let amount = reduced_reward(regs[2], 1);
            env.cpu.regs_mut()[2] = amount;
            if env.options.capture_frames {
                log!("Hunter Roguelike silver: {} -> {amount}", regs[2]);
            }
            return false;
        }
        ADD_SPIRIT_XP if (regs[2] as i32) > 0 => {
            // Spirit training also uses one-point increments. Keep those trainable.
            env.cpu.regs_mut()[2] = (regs[2] / 2).max(1);
            return false;
        }
        SILVER_AMOUNT => {
            // Native Silver pickup passes the raw ivar directly to addSilver:.
            let raw: i32 = ivar(env, receiver, SILVER_AMOUNT_IVAR);
            env.cpu.regs_mut()[0] = if raw > 0 { reduced_reward(raw as u32, 1) } else { raw as u32 };
            return true;
        }
        ENCOUNTER_DEALLOC => {
            env.objc.hunter_roguelike.habitat_encounters.remove(&receiver);
            return false;
        }
        MONSTER_XP_AWARD if lr == 0x16ee73 && env.objc.hunter_roguelike.rewards == Rewards::Wild
            && env.objc.hunter_roguelike.rescue.training.is_none() => {
            env.cpu.regs_mut()[0] = 0;
            return true;
        }
        AWARD_XP if lr != 0x16f1a7 => {
            env.cpu.regs_mut()[2] = regs[2] / 2;
            return false;
        }
        EGG_WHEEL_INIT => {
            env.objc.hunter_roguelike.preview_wheel = None;
            env.objc.hunter_roguelike.preview_cards.clear();
            return false;
        }
        BATTLE_START | CAPTURED | MAP_SET_POI | HAS_RECIPE | RECIPE_COUNT | WORLD_VICTORY | TOWN_VICTORY => (),
        UNSCHEDULE_UPDATE if lr == EGG_WHEEL_STOP_CALL => (),
        _ => return false,
    }
    let flags = env.cpu.cpsr();
    let restored = match address {
        BATTLE_START => { prepare_battle(env, receiver); None }
        CAPTURED => {
            // Capture succeeds before this callback. The native victory code and
            // Expansion's pending gold-capture journal both read this monster's level.
            rescue::caught(env, receiver, id::from_bits(regs[2]));
            progression::raise_captured_monster(env, id::from_bits(regs[2]));
            None
        }
        MAP_SET_POI => {
            if let Some(bonus) = bonus_at(env, id::from_bits(regs[2])) {
                env.objc.hunter_roguelike.map_bonus = bonus;
            }
            None
        }
        WORLD_VICTORY | TOWN_VICTORY => {
            adjust_victory_loot(env, receiver, if address == WORLD_VICTORY { 64 } else { 56 });
            None
        }
        UNSCHEDULE_UPDATE => guide_gold_wheel(env, receiver, regs[Cpu::SP])
            .map(|provider| (8, provider.to_bits(), false)),
        HAS_RECIPE | RECIPE_COUNT => {
            let book: id = msg_class![env; MonsterpediaBookData sharedInstance];
            let value = if address == HAS_RECIPE {
                let species = id::from_bits(regs[2]);
                let ingredients: id = msg![env; book ingredientsForCombineType:species];
                let count: u32 = msg![env; ingredients count];
                (count > 0).then_some(1)
            } else {
                let combines: id = msg![env; book combines];
                let count: u32 = msg![env; combines count];
                (count > 0).then_some(count)
            };
            value.map(|value| (0, value, true))
        }
        _ => unreachable!(),
    };
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
    if let Some((index, value, handled)) = restored {
        env.cpu.regs_mut()[index] = value;
        return handled;
    }
    false
}

pub(super) fn after_guest_call(env: &mut Environment, receiver: id, imp: GuestFunction) {
    if env.options.hunter_roguelike { dungeon_silver::after_guest_call(env, imp); }
    let address = imp.addr_with_thumb_bit();
    let lr = env.cpu.regs()[Cpu::LR];
    if env.options.hunter_roguelike { rescue::after(env, receiver, address); }
    if address == AWARD_BATTLE_XP {
        env.objc.hunter_roguelike.experience.enabled = false;
    } else if address == MONSTER_XP_AWARD && lr == 0x16ee73 && env.objc.hunter_roguelike.experience.enabled {
        let regs = *env.cpu.regs();
        let flags = env.cpu.cpsr();
        let level: u32 = msg![env; receiver level];
        *env.cpu.regs_mut() = regs;
        env.cpu.set_cpsr(flags);
        env.objc.hunter_roguelike.experience.opponents.push((level, regs[0]));
    } else if !env.options.hunter_roguelike {
        return;
    } else if address == EGG_SLOT_DISPLAY && lr == EGG_PREVIEW_DISPLAY_CALL {
        let regs = env.cpu.regs();
        let wheel: id = env.mem.read(ConstPtr::from_bits(regs[Cpu::SP] + 0x58));
        let display = id::from_bits(regs[0]);
        if display != nil {
            env.objc.hunter_roguelike.preview_wheel = Some(wheel);
            env.objc.hunter_roguelike.preview_cards.push((receiver, display));
        }
    } else if address == BUILD_ENCOUNTER_DATA && lr == DUNGEON_ENCOUNTER_DATA_RETURN {
        let regs = *env.cpu.regs();
        let flags = env.cpu.cpsr();
        let data = id::from_bits(regs[0]);
        let scripted: bool = msg![env; data wasFixedEncounter];
        let rewards = battle_rewards(false, false, scripted);
        adjust_generated_silver(env, data, rewards);
        *env.cpu.regs_mut() = regs;
        env.cpu.set_cpsr(flags);
    } else if env.options.zalibas_expansion && address == BUILD_ENCOUNTER_DATA
        && lr == START_BATTLE_EVENT_DATA_RETURN
    {
        let regs = *env.cpu.regs();
        let flags = env.cpu.cpsr();
        // Strip silver before the event converts its data into loot for the scene.
        if is_habitat_event(env, id::from_bits(regs[8])) {
            adjust_generated_silver(env, id::from_bits(regs[0]), Rewards::Wild);
        }
        *env.cpu.regs_mut() = regs;
        env.cpu.set_cpsr(flags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habitat_rewards_override_scripted_and_normal_rewards() {
        assert_eq!(battle_rewards(true, false, true), Rewards::Wild);
        assert_eq!(battle_rewards(true, false, false), Rewards::Wild);
        assert_eq!(battle_rewards(true, true, true), Rewards::Wild);
        assert_eq!(battle_rewards(false, false, true), Rewards::Story);
        assert_eq!(battle_rewards(false, false, false), Rewards::Wild);
        assert_eq!(battle_rewards(false, true, true), Rewards::Normal);
    }

    #[test]
    fn authored_habitats_and_normalized_arena_keep_their_levels() {
        assert!(uses_regional_bonus(true, false, false));
        assert!(!uses_regional_bonus(true, true, false));
        assert!(!uses_regional_bonus(true, false, true));
        assert!(!uses_regional_bonus(false, false, false));
    }

    #[test]
    fn encounter_rewards_are_independent_of_normal_rewards() {
        for value in [0, 1, 400, u32::MAX / 2] {
            assert_eq!(Rewards::Wild.raw_silver(value), 0);
            assert_eq!(Rewards::Story.raw_silver(value), value * 2);
            assert_eq!(Rewards::Normal.raw_silver(value), value);
        }
    }

    #[test]
    fn towns_use_nearby_regional_waypoints() {
        let regions = BTreeMap::from([("over-24x112".into(), 1), ("over-40x51".into(), 13)]);
        assert_eq!(roguelike_bonus(&regions, "over-26x111"), Some(1));
        assert_eq!(roguelike_bonus(&regions, "over-42x47"), Some(13));
        assert_eq!(roguelike_bonus(&regions, "room-4x4"), None);
    }

    #[test]
    fn silver_discount_applies_once_after_the_encounter_multiplier() {
        assert_eq!(reduced_reward(Rewards::Story.raw_silver(101), 1), 161);
        assert_eq!(reduced_reward(i32::MAX as u32, 1), 1_717_986_917);
    }
}
