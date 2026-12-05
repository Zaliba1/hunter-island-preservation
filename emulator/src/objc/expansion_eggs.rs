/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Carry paid and one-time egg handoffs across process exits.

use super::{Dispatch, Environment, get_static_str, id, journal_checkpoint, msg, msg_class, nil, save};
use crate::cpu::Cpu;
use crate::libc::stdlib::{arc4random_seed, replace_arc4random_seed};

const KEY: &str = "ZalibasExpansion.PendingEggs.v1";
const PAID: u32 = 0x1a836d;
const MULTI: u32 = 0x1c04dd;
const MULTI_FROM_STORE: u32 = 0x1a9a1f;
const ADD: u32 = 0x7c641;
const ADD_FROM_STORE: u32 = 0x1a9aa7;
const ADD_FROM_LOOT: u32 = 0x108bf1;
const ADD_FROM_MULTI: u32 = 0x1c0657;
const ADD_FROM_EGG: u32 = 0xaffff;
const LOOT: u32 = 0x108919;
const GIVE_ITEMS: u32 = 0xc131d;
const COMPLETE_QUEST: u32 = 0x7d581;
const CLAIM_CATCH_QUEST: u32 = 0x12a075;
const TOURNAMENT_REWARD: u32 = 0x9b2d9;
const WORLD_REWARD: u32 = 0x9bc91;
const OPEN: u32 = 0xaeaa1;
const SPIN_AGAIN: u32 = 0xaeed1;
const PROVIDERS: u32 = 0xae661;
const SHOW_WHEEL: u32 = 0xd21b1;
const SHOW_PRIZE: u32 = 0xaf531;
const PROVIDER_ITEM: u32 = 0x1bdea1;
const SELECTED_ITEM_RETURN: u32 = 0x141037;
const KEEP: u32 = 0xaf0b1;
const SELL: u32 = 0xaf149;
const FEED: u32 = 0xaf1e5;
const KEEP_RETURN: u32 = 0xaf123;
const SELL_RETURN: u32 = 0xaf1a5;
const FEED_RETURN: u32 = 0xaf29f;
const FEED_FALLBACK_RETURN: u32 = 0xaf3e3;
const ADD_BENCH: u32 = 0x7cb95;
const ADD_CURRENCY: u32 = 0xe1b09;
const EAT: u32 = 0xbcb61;
const SLOT_REWARDER_OFFSET: u32 = 184;
const ROUND_ITEMS_OFFSET: u32 = 0x38;

#[derive(Default)]
pub(super) struct State {
    depth: u32,
    defer_save: bool,
    dirty: bool,
    checkout: bool,
    reward_sources: u32,
    items: Vec<id>,
    wheel_seed: Option<u32>,
    restoring: bool,
}

pub(in crate::objc) enum After {
    Checkout,
    RewardSource,
    Finish,
    RemoveItem(id),
    Selected(id, id),
}

pub(super) fn observes(address: u32) -> bool {
    matches!(address, PAID | MULTI | ADD | LOOT | GIVE_ITEMS | COMPLETE_QUEST | CLAIM_CATCH_QUEST
        | TOURNAMENT_REWARD | WORLD_REWARD | OPEN | SPIN_AGAIN | PROVIDERS
        | SHOW_WHEEL | SHOW_PRIZE | PROVIDER_ITEM | KEEP | SELL | FEED
        | ADD_BENCH | ADD_CURRENCY | EAT)
}

pub(super) fn defers_save(env: &mut Environment) -> bool {
    let state = &mut env.objc.expansion_save.eggs;
    if state.depth == 0 {
        return false;
    }
    state.defer_save = true;
    true
}

pub(super) fn busy(env: &Environment) -> bool {
    env.objc.expansion_save.eggs.depth != 0
}

fn transaction(env: &mut Environment, after: After) -> Dispatch {
    env.objc.expansion_save.eggs.depth += 1;
    Dispatch::After(super::After::Eggs(after))
}

fn tracked(env: &Environment, item: id) -> bool {
    env.objc.expansion_save.eggs.items.first() == Some(&item)
}

fn is_kind(env: &mut Environment, item: id, class: &str) -> bool {
    let class = env.objc.get_known_class(class, &mut env.mem);
    msg![env; item isKindOfClass:class]
}

fn contains_egg(env: &mut Environment, items: id) -> bool {
    let count: u32 = msg![env; items count];
    (0..count).any(|index| {
        let item: id = msg![env; items objectAtIndex:index];
        is_kind(env, item, "Egg")
    })
}

fn get(env: &mut Environment, dictionary: id, key: &'static str) -> id {
    let key = get_static_str(env, key);
    msg![env; dictionary objectForKey:key]
}

fn set(env: &mut Environment, dictionary: id, key: &'static str, value: id) {
    let key = get_static_str(env, key);
    if value == nil {
        () = msg![env; dictionary removeObjectForKey:key];
    } else {
        () = msg![env; dictionary setObject:value forKey:key];
    }
}

fn set_int(env: &mut Environment, dictionary: id, key: &'static str, value: i32) {
    let number: id = msg_class![env; NSNumber numberWithInt:value];
    set(env, dictionary, key, number);
}

fn int(env: &mut Environment, dictionary: id, key: &'static str) -> i32 {
    let number = get(env, dictionary, key);
    msg![env; number intValue]
}

fn currency_fields(env: &mut Environment, currency: id, record: id) {
    if currency != nil {
        let kind: i32 = msg![env; currency type];
        let amount: i32 = msg![env; currency amount];
        set_int(env, record, "currency", kind);
        set_int(env, record, "price", amount);
    }
}

fn currency_from(env: &mut Environment, record: id) -> id {
    if get(env, record, "currency") == nil {
        return nil;
    }
    let kind = int(env, record, "currency");
    let amount = int(env, record, "price");
    msg_class![env; CurrencyAmount currencyWithType:kind amount:amount]
}

fn describe(env: &mut Environment, item: id) -> id {
    if item == nil {
        return nil;
    }
    let record: id = msg_class![env; NSMutableDictionary dictionary];
    if is_kind(env, item, "Gold") || is_kind(env, item, "Silver") {
        let name = if is_kind(env, item, "Gold") { "Gold" } else { "Silver" };
        let name = get_static_str(env, name);
        let amount: i32 = msg![env; item amount];
        set(env, record, "pile", name);
        set_int(env, record, "amount", amount);
        return record;
    }
    let data: id = msg![env; item constructSavedDataWithRootParent:nil];
    if data == nil {
        return nil;
    }
    set(env, record, "item", data);
    if is_kind(env, item, "Egg") {
        let feed: bool = msg![env; item blockFeed];
        let sell: bool = msg![env; item blockSell];
        let spin: bool = msg![env; item blockSpinAgain];
        let fever: bool = msg![env; item feverForced];
        let chance: f32 = msg![env; item feverChance];
        let suffix: id = msg![env; item slotShellSuffix];
        let interior: id = msg![env; item interiorImage];
        let price: id = msg![env; item priceToOpen];
        set_int(env, record, "egg", 1);
        set_int(env, record, "flags", i32::from(feed) | i32::from(sell) << 1
            | i32::from(spin) << 2 | i32::from(fever) << 3);
        set_int(env, record, "chance", chance.to_bits() as i32);
        set(env, record, "shell", suffix);
        set(env, record, "interior", interior);
        currency_fields(env, price, record);
    }
    record
}

fn recreate(env: &mut Environment, record: id) -> id {
    let pile = get(env, record, "pile");
    if pile != nil {
        let gold = get_static_str(env, "Gold");
        let gold: bool = msg![env; pile isEqualToString:gold];
        let amount = int(env, record, "amount");
        return if gold {
            msg_class![env; Gold pileOfGoldWithAmount:amount]
        } else {
            msg_class![env; Silver pileOfSilverWithAmount:amount]
        };
    }
    let data = get(env, record, "item");
    if data == nil {
        return nil;
    }
    let item: id = msg_class![env; Renderable renderableFromSaveData:data withRootParent:nil];
    if int(env, record, "egg") == 1 && is_kind(env, item, "Egg") {
        let flags = int(env, record, "flags");
        let chance = f32::from_bits(int(env, record, "chance") as u32);
        let shell = get(env, record, "shell");
        let interior = get(env, record, "interior");
        let price = currency_from(env, record);
        () = msg![env; item setBlockFeed:(flags & 1 != 0)];
        () = msg![env; item setBlockSell:(flags & 2 != 0)];
        () = msg![env; item setBlockSpinAgain:(flags & 4 != 0)];
        () = msg![env; item setFeverForced:(flags & 8 != 0)];
        () = msg![env; item setFeverChance:chance];
        () = msg![env; item setSlotShellSuffix:shell];
        () = msg![env; item setInteriorImage:interior];
        () = msg![env; item setPriceToOpen:price];
    }
    item
}

fn ledger(env: &mut Environment) -> id {
    let save = save(env);
    let key = get_static_str(env, KEY);
    msg![env; save propertyValueForKey:key]
}

fn write(env: &mut Environment, ledger: id) {
    let save = save(env);
    let key = get_static_str(env, KEY);
    if ledger == nil {
        () = msg![env; save removeProperty:key];
    } else {
        () = msg![env; save setPropertyValue:ledger forKey:key];
    }
    env.objc.expansion_save.eggs.dirty = true;
    flush(env);
}

fn flush(env: &mut Environment) {
    let state = &mut env.objc.expansion_save.eggs;
    if state.depth == 0 && (state.dirty || state.defer_save) {
        state.dirty = false;
        state.defer_save = false;
        journal_checkpoint(env);
    }
}

fn begin(env: &mut Environment, items: id, loot: bool) {
    if ledger(env) != nil {
        return;
    }
    let count: u32 = msg![env; items count];
    if !(1..=64).contains(&count) {
        return;
    }
    let live: Vec<id> = (0..count)
        .map(|index| msg![env; items objectAtIndex:index])
        .collect();
    if !live.iter().any(|&item| is_kind(env, item, "Egg")) {
        return;
    }
    let records: id = msg_class![env; NSMutableArray array];
    for &item in &live {
        let data = describe(env, item);
        if data == nil {
            return;
        }
        () = msg![env; records addObject:data];
    }
    let ledger: id = msg_class![env; NSMutableDictionary dictionary];
    set(env, ledger, "items", records);
    set_int(env, ledger, "loot", i32::from(loot));
    env.objc.expansion_save.eggs.items = live;
    write(env, ledger);
}

fn change_item(env: &mut Environment, index: usize, item: Option<id>) {
    let previous = ledger(env);
    let records = get(env, previous, "items");
    let records: id = msg_class![env; NSMutableArray arrayWithArray:records];
    let count: u32 = msg![env; records count];
    let record_index = index as u32;
    if record_index >= count {
        return;
    }
    if let Some(item) = item {
        let replacement = describe(env, item);
        if replacement == nil {
            return;
        }
        () = msg![env; records replaceObjectAtIndex:record_index withObject:replacement];
        env.objc.expansion_save.eggs.items[index] = item;
    } else {
        () = msg![env; records removeObjectAtIndex:record_index];
        env.objc.expansion_save.eggs.items.remove(index);
    }
    let count: u32 = msg![env; records count];
    if count == 0 {
        write(env, nil);
        return;
    }
    let current: id = if index > 0 {
        msg_class![env; NSMutableDictionary dictionaryWithDictionary:previous]
    } else {
        env.objc.expansion_save.eggs.wheel_seed = None;
        msg_class![env; NSMutableDictionary dictionary]
    };
    set(env, current, "items", records);
    write(env, current);
}

fn remember_wheel(env: &mut Environment, egg: id, flags: i32) {
    let Some(seed) = env.objc.expansion_save.eggs.wheel_seed.take() else { return };
    let show_seed = arc4random_seed(env);
    let previous = ledger(env);
    let current: id = msg_class![env; NSMutableDictionary dictionaryWithDictionary:previous];
    let record = describe(env, egg);
    if record != nil {
        set(env, current, "openEgg", record);
        set_int(env, current, "providerSeed", seed as i32);
        set_int(env, current, "showSeed", show_seed as i32);
        set_int(env, current, "wheelFlags", flags);
        set(env, current, "reward", nil);
        set_int(env, current, "loot", 0);
        write(env, current);
    }
}

fn remember_selection(env: &mut Environment, provider: id, item: id) {
    let previous = ledger(env);
    if previous == nil || get(env, previous, "reward") != nil {
        return;
    }
    let record = describe(env, item);
    if record == nil {
        return;
    }
    let sell_price: id = msg![env; provider sellPrice];
    let currency: id = msg_class![env; NSMutableDictionary dictionary];
    currency_fields(env, sell_price, currency);
    let current: id = msg_class![env; NSMutableDictionary dictionaryWithDictionary:previous];
    set(env, current, "reward", record);
    set(env, current, "sellPrice", currency);
    set_int(env, current, "loot", 0);
    write(env, current);
}

fn reopen_egg(env: &mut Environment, egg: id) -> bool {
    let current = ledger(env);
    let reward = get(env, current, "reward");
    if reward != nil {
        let item = recreate(env, reward);
        if item == nil {
            return false;
        }
        let sell_price = get(env, current, "sellPrice");
        let sell_price = currency_from(env, sell_price);
        let provider: id = msg_class![env; EggSlotProvider alloc];
        let provider: id = msg![env; provider init];
        () = msg![env; provider setRenderable:item];
        () = msg![env; provider setSellPrice:sell_price];
        () = msg![env; provider setAwarded:true];
        () = msg![env; egg showRewardForProvider:provider];
        () = msg![env; provider release];
        return true;
    }
    if get(env, current, "openEgg") == nil {
        return false;
    }
    let seed = int(env, current, "providerSeed") as u32;
    let show_seed = int(env, current, "showSeed") as u32;
    let flags = int(env, current, "wheelFlags");
    let settings: id = msg_class![env; GameSettings sharedInstance];
    let ui: id = msg![env; settings ui];
    let original = replace_arc4random_seed(env, seed);
    let providers: id = msg![env; egg slotProviders];
    replace_arc4random_seed(env, show_seed);
    () = msg![env; ui showSlotNodeWithProviders:providers rewarder:egg
        feverPossible:(flags & 1 != 0) feverEnabled:(flags & 2 != 0)
        feverStartedThisSpin:(flags & 4 != 0)];
    replace_arc4random_seed(env, original);
    true
}

pub(super) fn restore(env: &mut Environment) {
    if !env.objc.expansion_save.eggs.items.is_empty() || busy(env) {
        return;
    }
    let pending = ledger(env);
    let records = get(env, pending, "items");
    let count: u32 = msg![env; records count];
    if !(1..=64).contains(&count) {
        return;
    }
    let items: id = msg_class![env; NSMutableArray array];
    let open = get(env, pending, "openEgg");
    let mut live = Vec::new();
    for index in 0..count {
        let record = if index == 0 && open != nil {
            open
        } else {
            msg![env; records objectAtIndex:index]
        };
        let item = recreate(env, record);
        if item == nil {
            return;
        }
        live.push(item);
        () = msg![env; items addObject:item];
    }
    env.objc.expansion_save.eggs.items = live;
    if int(env, pending, "loot") != 0 {
        let _: id = msg_class![env; LootPageProvider showLootManagementPopupWithItems:items];
    } else {
        () = msg_class![env; MultiItemLootNode showNodeWithItems:items];
    }
}

pub(super) fn before(env: &mut Environment, address: u32, receiver: id, arg: id, regs: [u32; 16]) -> Dispatch {
    let return_address = regs[Cpu::LR];
    match address {
        PAID if (regs[3] as i32) > 0 && is_kind(env, arg, "StoreEggElement") => {
            env.objc.expansion_save.eggs.checkout = true;
            return transaction(env, After::Checkout);
        }
        MULTI if return_address == MULTI_FROM_STORE && env.objc.expansion_save.eggs.checkout => {
            begin(env, arg, false);
        }
        GIVE_ITEMS | COMPLETE_QUEST | CLAIM_CATCH_QUEST | TOURNAMENT_REWARD | WORLD_REWARD => {
            let eligible = match address {
                GIVE_ITEMS => {
                    let unique: id = msg![env; receiver uniqueIdentifier];
                    let non_unique: bool = msg![env; receiver forceNotUnique];
                    unique != nil && !non_unique
                }
                TOURNAMENT_REWARD => {
                    let items: id = env.mem.read((receiver.cast::<u8>() + ROUND_ITEMS_OFFSET).cast());
                    contains_egg(env, items)
                }
                _ => true,
            };
            if eligible {
                env.objc.expansion_save.eggs.reward_sources += 1;
                return transaction(env, After::RewardSource);
            }
        }
        LOOT if env.objc.expansion_save.eggs.reward_sources > 0
            && matches!(return_address, 0xc1683 | 0x7d675 | 0x12a459 | 0x9b40f | 0x9bd99) =>
        {
            begin(env, arg, true);
        }
        ADD => {
            if return_address == ADD_FROM_EGG && tracked(env, id::from_bits(regs[8])) {
                if is_kind(env, arg, "Egg") {
                    let source = id::from_bits(regs[8]);
                    let blocked: bool = msg![env; source blockFeed];
                    if blocked {
                        () = msg![env; arg setBlockFeed:true];
                    }
                    change_item(env, 0, Some(arg));
                } else {
                    return transaction(env, After::RemoveItem(id::from_bits(regs[8])));
                }
            }
            if return_address == ADD_FROM_STORE && env.objc.expansion_save.eggs.checkout {
                let items: id = msg_class![env; NSArray arrayWithObject:arg];
                begin(env, items, false);
            }
            if matches!(return_address, ADD_FROM_LOOT | ADD_FROM_MULTI)
                && env.objc.expansion_save.eggs.items.contains(&arg)
                && !is_kind(env, arg, "Egg")
            {
                return transaction(env, After::RemoveItem(arg));
            }
        }
        OPEN if tracked(env, receiver) && !env.objc.expansion_save.eggs.restoring => {
            env.objc.expansion_save.eggs.restoring = true;
            let reopened = reopen_egg(env, receiver);
            env.objc.expansion_save.eggs.restoring = false;
            if reopened {
                return Dispatch::Return(1);
            }
            return transaction(env, After::Finish);
        }
        SPIN_AGAIN if tracked(env, receiver) => {
            return transaction(env, After::Finish);
        }
        PROVIDERS if tracked(env, receiver) && !env.objc.expansion_save.eggs.restoring => {
            let seed = arc4random_seed(env);
            env.objc.expansion_save.eggs.wheel_seed = Some(seed);
        }
        SHOW_WHEEL if tracked(env, id::from_bits(regs[3])) && !env.objc.expansion_save.eggs.restoring => {
            let stack = crate::mem::Ptr::<u32, false>::from_bits(regs[Cpu::SP]);
            let flags = (0..3).fold(0, |flags, index| {
                flags | (i32::from(env.mem.read(stack + index) != 0) << index)
            });
            remember_wheel(env, id::from_bits(regs[3]), flags);
        }
        PROVIDER_ITEM if return_address == SELECTED_ITEM_RETURN => {
            let slot = id::from_bits(regs[4]);
            let rewarder: id = env.mem.read((slot.cast::<u8>() + SLOT_REWARDER_OFFSET).cast());
            if tracked(env, rewarder) {
                return transaction(env, After::Selected(receiver, rewarder));
            }
        }
        SHOW_PRIZE if tracked(env, receiver) => {
            let previous = ledger(env);
            if get(env, previous, "reward") == nil {
                let item: id = msg![env; arg renderable];
                remember_selection(env, arg, item);
            }
            return transaction(env, After::Finish);
        }
        KEEP | SELL | FEED if tracked(env, receiver) => return transaction(env, After::Finish),
        ADD_BENCH | ADD_CURRENCY | EAT if busy(env) => {
            let matches_award = matches!((address, return_address),
                (ADD_BENCH, KEEP_RETURN | FEED_FALLBACK_RETURN)
                | (ADD_CURRENCY, SELL_RETURN) | (EAT, FEED_RETURN));
            if matches_award {
                if let Some(egg) = env.objc.expansion_save.eggs.items.first().copied() {
                    return transaction(env, After::RemoveItem(egg));
                }
            }
        }
        _ => {}
    }
    Dispatch::Continue
}

pub(super) fn after(env: &mut Environment, action: After) {
    match action {
        After::Checkout => env.objc.expansion_save.eggs.checkout = false,
        After::RewardSource => env.objc.expansion_save.eggs.reward_sources -= 1,
        After::Finish => {}
        After::RemoveItem(item) => {
            if let Some(index) = env.objc.expansion_save.eggs.items.iter().position(|&entry| entry == item) {
                change_item(env, index, None);
            }
        }
        After::Selected(provider, egg) => {
            let item = id::from_bits(env.cpu.regs()[0]);
            if tracked(env, egg) && item != nil {
                remember_selection(env, provider, item);
            }
        }
    }
    env.objc.expansion_save.eggs.depth -= 1;
    flush(env);
}
