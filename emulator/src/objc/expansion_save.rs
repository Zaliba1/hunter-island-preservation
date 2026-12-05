/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Durability boundaries and egg reward handoffs for Hunter Island 2.02 Expansion.

use super::{id, msg, msg_class, nil};
use crate::cpu::Cpu;
use crate::environment::ThreadId;
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::Environment;
use std::collections::HashMap;

#[path = "expansion_captures.rs"]
mod captures;
#[path = "expansion_eggs.rs"]
mod eggs;

const LOAD: u32 = 0xdccc1;
const SHOP_PURCHASE: u32 = 0x1a836d;
const SHOP_FINISHED: u32 = 0x1a8b19;
const GEM_PROMPT: u32 = 0x1a3319;
const GEM_EQUIP: u32 = 0x1a3791;
const GEM_KEEP: u32 = 0x1a3801;
const SAFE_SAVE: u32 = 0xdd705;
const SAVE: u32 = 0xdd7cd;
const SILVER_DEBIT_SAVE_RETURN: u32 = 0xe0475;
const GOLD_DEBIT_SAVE_RETURN: u32 = 0xe02c1;
const ARENA_ACTION: u32 = 0x1283c5;
const ARENA_ADVANCE: u32 = 0xdbd05;
const ARENA_ROUND_VICTORY: u32 = 0x9b2d9;
const ARENA_ROUND_LOOT_RETURN: u32 = 0x9b40f;
const ARENA_ROUND_ITEMS: u32 = 0x38;
const TOWN_ENTERED: u32 = 0x141fbd;
const LOOT_SHOW: u32 = 0x108919;
const LOOT_INIT: u32 = 0x10899d;
const LOOT_DEALLOC: u32 = 0x108a6d;
const LOOT_CLOSE: u32 = 0x108b2d;
const ADD_ITEM: u32 = 0x7c641;
const EGG_ITEM_HANDOFF_RETURN: u32 = 0xaffff;
const QUEST_START: u32 = 0x7d491;
const QUEST_END_EVENT: u32 = 0xc02b5;
const CONTENT_BLOCK: u32 = 0xdc349;
const ROUND_REWARD_KEY: &str = "ZalibasExpansion.PendingArenaGold.v1";

#[derive(Clone, Debug)]
enum Product {
    Recipe(String),
    UniqueGem(String),
}

impl Product {
    fn debit_save_return(&self) -> u32 {
        match self {
            Self::Recipe(_) => GOLD_DEBIT_SAVE_RETURN,
            Self::UniqueGem(_) => SILVER_DEBIT_SAVE_RETURN,
        }
    }

    fn received(&self, env: &mut Environment) -> bool {
        match self {
            Self::Recipe(name) => {
                let save = save(env);
                let key = from_rust_string(env, name.clone());
                let received: bool = msg![env; save hasCombineRecipeForMonsterSimpleType:key];
                () = msg![env; key release];
                received
            }
            Self::UniqueGem(name) => {
                let player: id = msg_class![env; Player sharedInstance];
                let bag: id = msg![env; player gems];
                let equipped: id = msg![env; player gemsInLicense];
                [bag, equipped].into_iter().any(|items| {
                    let count: u32 = msg![env; items count];
                    (0..count).any(|index| {
                        let gem: id = msg![env; items objectAtIndex:index];
                        gem_matches(env, gem, name)
                    })
                })
            }
        }
    }
}

#[derive(Debug)]
struct Checkout {
    product: Product,
    charging: bool,
    paid: bool,
    gem_choice_open: bool,
}

#[derive(Default)]
struct ThreadState {
    checkout: Option<Checkout>,
    arena_action: bool,
    prize_offer: Option<id>,
}

struct ArenaVictory {
    gold: i32,
    provider: Option<id>,
}

#[derive(Default)]
pub(super) struct State {
    threads: HashMap<ThreadId, ThreadState>,
    arena_prize: Option<id>,
    arena_victory: Option<ArenaVictory>,
    round_provider: Option<id>,
    collecting_round_reward: bool,
    checkpoint_requested: bool,
    captures: captures::State,
    eggs: eggs::State,
}

pub(super) enum After {
    Checkout,
    ShopReceipt,
    GemChoice,
    ArenaAction,
    PrizeOffer,
    ArenaVictory,
    ArenaRoundOffer,
    ArenaRoundClaim(i32),
    TownEntered,
    LootClaim { provider: id, arena: bool },
    EggGoldCredit(i32),
    QuestStarted,
    QuestFinished,
    ContentUnblocked,
    GoldCaptureAttempt(bool),
    GoldCaptureVictory,
    Eggs(eggs::After),
}

pub(super) enum Dispatch {
    Continue,
    DeferSave,
    Return(u32),
    After(After),
}

pub(super) fn observes(address: u32) -> bool {
    matches!(address, LOAD | SHOP_PURCHASE | SHOP_FINISHED | GEM_PROMPT | GEM_EQUIP | GEM_KEEP
        | SAFE_SAVE | SAVE | ARENA_ACTION | ARENA_ADVANCE | ARENA_ROUND_VICTORY | TOWN_ENTERED
        | LOOT_SHOW | LOOT_INIT | LOOT_DEALLOC | LOOT_CLOSE
        | ADD_ITEM | QUEST_START | QUEST_END_EVENT | CONTENT_BLOCK)
        || captures::observes(address) || eggs::observes(address)
}

fn save(env: &mut Environment) -> id {
    msg_class![env; UserSavedData sharedInstance]
}

fn gem_matches(env: &mut Environment, gem: id, name: &str) -> bool {
    let full_name: id = msg![env; gem fullName];
    full_name != nil && to_rust_string(env, full_name) == name
}

fn checkpoint(env: &mut Environment) {
    let state = &env.objc.expansion_save;
    if !state.checkpoint_requested || state.arena_prize.is_some() || state.arena_victory.is_some()
        || state.collecting_round_reward || state.captures.committing || eggs::busy(env)
    {
        return;
    }
    let blocked: bool = msg_class![env; UserSavedData isBlockingConentSaving];
    if blocked {
        return;
    }
    let save = save(env);
    if save != nil {
        env.objc.expansion_save.checkpoint_requested = false;
        () = msg![env; save setSaveFileDirty];
        () = msg![env; save saveToFile];
    }
}

fn arena_round_gold(env: &mut Environment, encounter: id) -> Option<i32> {
    // The verified TournamentEncounter implementation reads this array
    // before comparing its one-time claim and opening the loot window.
    let items: id = env.mem.read((encounter.cast::<u8>() + ARENA_ROUND_ITEMS).cast());
    let count: u32 = msg![env; items count];
    if count != 1 {
        return None;
    }
    let item: id = msg![env; items objectAtIndex:0u32];
    let gold_class = env.objc.get_known_class("Gold", &mut env.mem);
    let is_gold: bool = msg![env; item isKindOfClass:gold_class];
    if !is_gold {
        return None;
    }
    let amount: i32 = msg![env; item amount];
    (amount > 0).then_some(amount)
}

fn pending_round_reward(env: &mut Environment) -> i32 {
    let save = save(env);
    let key = get_static_str(env, ROUND_REWARD_KEY);
    let value: id = msg![env; save propertyValueForKey:key];
    msg![env; value intValue]
}

fn reopen_round_reward(env: &mut Environment) {
    if env.objc.expansion_save.round_provider.is_some() {
        return;
    }
    let amount = pending_round_reward(env);
    if amount > 0 {
        let item: id = msg_class![env; Gold pileOfGoldWithAmount:amount];
        if item != nil {
            let items: id = msg_class![env; NSArray arrayWithObject:item];
            let provider: id = msg_class![env; LootPageProvider showLootManagementPopupWithItems:items];
            if provider != nil {
                env.objc.expansion_save.round_provider = Some(provider);
            }
        }
    }
}

fn request_checkpoint(env: &mut Environment) {
    env.objc.expansion_save.checkpoint_requested = true;
    checkpoint(env);
}

fn journal_checkpoint(env: &mut Environment) {
    let save = save(env);
    if save != nil {
        () = msg![env; save setSaveFileDirty];
        // The guest always serializes properties and the player. Its safe
        // path retains the last world snapshot while a battle or popup is open.
        () = msg![env; save safeSaveToFile];
    }
}

fn product(env: &mut Environment, offer: id) -> Option<Product> {
    let value: id = msg![env; offer itemType];
    if value == nil {
        return None;
    }
    let value = to_rust_string(env, value).into_owned();
    if value == "DestroyOnPickup.Recipe" {
        let arguments: id = msg![env; offer itemArguments];
        let key = get_static_str(env, "combineName");
        let name: id = msg![env; arguments objectForKey:key];
        return (name != nil).then(|| Product::Recipe(to_rust_string(env, name).into_owned()));
    }
    value.starts_with("Gems.Uniques.").then_some(Product::UniqueGem(value))
}

fn refresh_egg_offer(env: &mut Environment, offer: id) {
    let egg_offer = env.objc.get_known_class("StoreEggElement", &mut env.mem);
    let is_egg: bool = msg![env; offer isKindOfClass:egg_offer];
    if is_egg {
        // The purchase popup can outlive fever. Use the same refresh as
        // reopening that offer, before the original debit and egg creation.
        () = msg![env; offer resetChanges];
    }
}

fn deterministic_rewards(env: &mut Environment, elements: id, arena: bool) -> bool {
    let count: u32 = msg![env; elements count];
    if !(1..=16).contains(&count) {
        return false;
    }
    let silver = env.objc.get_known_class("Silver", &mut env.mem);
    let gold = env.objc.get_known_class("Gold", &mut env.mem);
    let slots = env.objc.get_known_class("PartySizeBonus", &mut env.mem);
    let join = env.objc.get_known_class("MonsterJoin", &mut env.mem);
    (0..count).all(|index| {
        let item: id = msg![env; elements objectAtIndex:index];
        let currency: bool = msg![env; item isKindOfClass:silver];
        let gold: bool = msg![env; item isKindOfClass:gold];
        let extra_slot: bool = msg![env; item isKindOfClass:slots];
        let monster: bool = arena && msg![env; item isKindOfClass:join];
        currency || gold || extra_slot || monster
    })
}

pub(super) fn before(env: &mut Environment, address: u32, receiver: id) -> Dispatch {
    let thread = env.current_thread;
    let regs = *env.cpu.regs();
    let arg = id::from_bits(regs[2]);
    if let Some(action) = captures::before(env, address, arg, regs[3]) {
        return Dispatch::After(action);
    }
    if address == SHOP_PURCHASE && (regs[3] as i32) > 0 {
        refresh_egg_offer(env, arg);
    }
    if eggs::observes(address) {
        let action = eggs::before(env, address, receiver, arg, regs);
        if !matches!(action, Dispatch::Continue) {
            return action;
        }
    }
    match address {
        LOAD => env.objc.expansion_save = State::default(),
        SHOP_PURCHASE if (regs[3] as i32) > 0 => {
            if let Some(product) = (regs[3] == 1).then(|| product(env, arg)).flatten() {
                // Flush an earlier completed transition before starting this receipt.
                checkpoint(env);
                env.objc.expansion_save.threads.entry(thread).or_default().checkout = Some(Checkout {
                    product, charging: true, paid: false, gem_choice_open: false,
                });
                return Dispatch::After(After::Checkout);
            }
        }
        SAFE_SAVE | SAVE => {
            if eggs::defers_save(env) {
                return Dispatch::DeferSave;
            }
            let state = &mut env.objc.expansion_save;
            if state.arena_prize.is_some() || state.arena_victory.is_some()
                || state.collecting_round_reward || state.captures.committing
            {
                return Dispatch::DeferSave;
            }
            let checkout = state.threads.get_mut(&thread).and_then(|state| state.checkout.as_mut());
            if let Some(checkout) = checkout {
                if address == SAFE_SAVE && checkout.charging
                    && regs[Cpu::LR] == checkout.product.debit_save_return()
                {
                    checkout.paid = true;
                    return Dispatch::DeferSave;
                }
            }
        }
        SHOP_FINISHED => return Dispatch::After(After::ShopReceipt),
        GEM_PROMPT => {
            let checkout = env.objc.expansion_save.threads.get(&thread)
                .and_then(|state| state.checkout.as_ref());
            if let Some(Checkout { product: Product::UniqueGem(name), .. }) = checkout {
                let name = name.clone();
                if gem_matches(env, id::from_bits(regs[3]), &name) {
                    if let Some(checkout) = env.objc.expansion_save.threads.get_mut(&thread)
                        .and_then(|state| state.checkout.as_mut())
                    {
                        checkout.gem_choice_open = true;
                    }
                }
            }
        }
        GEM_EQUIP | GEM_KEEP => return Dispatch::After(After::GemChoice),
        ARENA_ACTION => {
            let state = env.objc.expansion_save.threads.entry(thread).or_default();
            state.arena_action = true;
            state.prize_offer = None;
            return Dispatch::After(After::ArenaAction);
        }
        LOOT_INIT => {
            if env.objc.expansion_save.threads.get(&thread).is_some_and(|state| state.arena_action)
                && deterministic_rewards(env, arg, true)
            {
                return Dispatch::After(After::PrizeOffer);
            }
        }
        ARENA_ADVANCE => {
            if let Some(state) = env.objc.expansion_save.threads.get_mut(&thread) {
                if let Some(offer) = state.prize_offer.take() {
                    env.objc.expansion_save.arena_prize = Some(offer);
                }
            }
        }
        ARENA_ROUND_VICTORY => {
            if let Some(gold) = arena_round_gold(env, receiver) {
                if pending_round_reward(env) == 0 {
                    env.objc.expansion_save.arena_victory = Some(ArenaVictory { gold, provider: None });
                    return Dispatch::After(After::ArenaVictory);
                }
            }
        }
        LOOT_SHOW if regs[Cpu::LR] == ARENA_ROUND_LOOT_RETURN
            && env.objc.expansion_save.arena_victory.is_some() =>
        {
            return Dispatch::After(After::ArenaRoundOffer);
        }
        TOWN_ENTERED => return Dispatch::After(After::TownEntered),
        LOOT_DEALLOC if env.objc.expansion_save.round_provider == Some(receiver) => {
            env.objc.expansion_save.round_provider = None;
        }
        LOOT_CLOSE => {
            if env.objc.expansion_save.round_provider == Some(receiver) {
                env.objc.expansion_save.collecting_round_reward = true;
                let save = save(env);
                let balance: i32 = msg![env; save goldAvailable];
                return Dispatch::After(After::ArenaRoundClaim(balance));
            }
            let arena = env.objc.expansion_save.arena_prize == Some(receiver);
            let elements: id = msg![env; receiver elements];
            if arena || deterministic_rewards(env, elements, false) {
                return Dispatch::After(After::LootClaim { provider: receiver, arena });
            }
        }
        ADD_ITEM if regs[Cpu::LR] == EGG_ITEM_HANDOFF_RETURN => {
            let egg_class = env.objc.get_known_class("Egg", &mut env.mem);
            let nested_egg: bool = msg![env; arg isKindOfClass:egg_class];
            if nested_egg {
                // Egg.showRewardForProvider: retains the original egg in r8
                // while passing the nested prize to Player.addItem:.
                let source = id::from_bits(regs[8]);
                let blocked: bool = msg![env; source blockFeed];
                if blocked {
                    () = msg![env; arg setBlockFeed:true];
                }
            }
            let gold_class = env.objc.get_known_class("Gold", &mut env.mem);
            let gold: bool = msg![env; arg isKindOfClass:gold_class];
            if gold {
                let save = save(env);
                let balance: i32 = msg![env; save goldAvailable];
                return Dispatch::After(After::EggGoldCredit(balance));
            }
        }
        QUEST_START => return Dispatch::After(After::QuestStarted),
        QUEST_END_EVENT => return Dispatch::After(After::QuestFinished),
        CONTENT_BLOCK if regs[2] == 0 => return Dispatch::After(After::ContentUnblocked),
        _ => {}
    }
    Dispatch::Continue
}

pub(super) fn after(env: &mut Environment, action: After) {
    let thread = env.current_thread;
    match action {
        After::Checkout | After::ShopReceipt | After::GemChoice => {
            let Some(state) = env.objc.expansion_save.threads.get_mut(&thread) else { return };
            if let Some(mut checkout) = state.checkout.take() {
                if matches!(action, After::Checkout) {
                    checkout.charging = false;
                }
                if checkout.paid {
                    if matches!(action, After::GemChoice) {
                        checkout.gem_choice_open = false;
                    }
                    let received = !checkout.gem_choice_open && checkout.product.received(env);
                    if received {
                        request_checkpoint(env);
                        return;
                    }
                }
                if checkout.charging || checkout.paid {
                    env.objc.expansion_save.threads.entry(thread).or_default().checkout = Some(checkout);
                }
            }
        }
        After::ArenaAction => {
            if let Some(state) = env.objc.expansion_save.threads.get_mut(&thread) {
                state.arena_action = false;
                state.prize_offer = None;
            }
        }
        After::PrizeOffer => {
            let provider = id::from_bits(env.cpu.regs()[0]);
            if provider != nil {
                env.objc.expansion_save.threads.entry(thread).or_default().prize_offer = Some(provider);
            }
        }
        After::ArenaRoundOffer => {
            let provider = id::from_bits(env.cpu.regs()[0]);
            if provider != nil {
                env.objc.expansion_save.arena_victory.as_mut().unwrap().provider = Some(provider);
            }
        }
        After::ArenaVictory => {
            let victory = env.objc.expansion_save.arena_victory.take().unwrap();
            if let Some(provider) = victory.provider {
                let save = save(env);
                let key = get_static_str(env, ROUND_REWARD_KEY);
                let gold = victory.gold;
                let amount: id = msg_class![env; NSNumber numberWithInt:gold];
                () = msg![env; save setPropertyValue:amount forKey:key];
                env.objc.expansion_save.round_provider = Some(provider);
            }
            request_checkpoint(env);
        }
        After::ArenaRoundClaim(before) => {
            let save = save(env);
            let balance: i32 = msg![env; save goldAvailable];
            if balance > before {
                let key = get_static_str(env, ROUND_REWARD_KEY);
                () = msg![env; save removeProperty:key];
            }
            env.objc.expansion_save.round_provider = None;
            env.objc.expansion_save.collecting_round_reward = false;
            request_checkpoint(env);
        }
        After::TownEntered => {
            captures::restore(env);
            reopen_round_reward(env);
            eggs::restore(env);
        }
        After::LootClaim { provider, arena } => {
            if arena && env.objc.expansion_save.arena_prize == Some(provider) {
                env.objc.expansion_save.arena_prize = None;
            }
            request_checkpoint(env);
        }
        After::EggGoldCredit(before) => {
            let save = save(env);
            let balance: i32 = msg![env; save goldAvailable];
            if balance > before {
                request_checkpoint(env);
            }
        }
        After::QuestStarted if env.cpu.regs()[0] != 0 => request_checkpoint(env),
        After::QuestFinished => request_checkpoint(env),
        After::ContentUnblocked => checkpoint(env),
        After::QuestStarted => {}
        After::GoldCaptureAttempt(previous) => env.objc.expansion_save.captures.using_gold = previous,
        After::GoldCaptureVictory => captures::finish_victory(env),
        After::Eggs(action) => eggs::after(env, action),
    }
}
