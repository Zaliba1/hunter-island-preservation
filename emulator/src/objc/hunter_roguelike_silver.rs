// SPDX-License-Identifier: MPL-2.0
//! Persistent silver from dungeon chests in Hunter Island 2.02.

use super::objects;
use crate::abi::GuestFunction;
use crate::cpu::Cpu;
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::objc::{id, msg, msg_class, nil, release};
use crate::Environment;

const CUSTOMIZE_ROOMS: u32 = 0x90115;
const BUILD_ROOM_TREASURE: u32 = 0x8d7c9;
const BUILD_ROOM_TREASURE_RETURN: u32 = 0x910d5;
const PICK_UP_SILVER: u32 = 0xb28e1;
const FLOOR_PREFIX: &str = "Roguelike.DungeonSilver.";

pub(super) fn is_persistent_pickup(env: &mut Environment, silver: id) -> bool {
    let name: id = msg![env; silver instanceName];
    name != nil && to_rust_string(env, name).starts_with(FLOOR_PREFIX)
}

// Positive entries are available. Negative entries record both the original
// amount and the fact that its chest was opened. An empty ledger is a visit.
struct FloorSilver(Vec<i32>);

impl FloorSilver {
    fn from_rooms(rooms: &[RoomTreasure]) -> Self {
        Self(rooms.iter().map(|room| room.silver).filter(|&amount| amount > 0).collect())
    }

    fn pending(&self) -> impl Iterator<Item = (usize, i32)> + '_ {
        self.0.iter().copied().enumerate().filter(|&(_, amount)| amount > 0)
    }

    fn claim(&mut self, index: usize) -> Option<i32> {
        let entry = self.0.get_mut(index)?;
        let amount = *entry;
        if amount <= 0 {
            return None;
        }
        *entry = -amount;
        Some(amount)
    }
}

struct RoomTreasure {
    arguments: id,
    guarded: bool,
    other_items: Vec<id>,
    silver: i32,
    had_silver: bool,
}

fn field(env: &mut Environment, dictionary: id, name: &'static str) -> id {
    let key = get_static_str(env, name);
    msg![env; dictionary objectForKey:key]
}

fn put(env: &mut Environment, dictionary: id, name: &'static str, value: id) {
    let key = get_static_str(env, name);
    () = msg![env; dictionary setObject:value forKey:key];
}

fn floor_silver(env: &mut Environment, save: id, key: id) -> Option<FloorSilver> {
    let stored: id = msg![env; save propertyValueForKey:key];
    if stored == nil {
        return None;
    }
    let amounts = objects(env, stored)
        .into_iter()
        .map(|value| msg![env; value intValue])
        .collect();
    Some(FloorSilver(amounts))
}

fn set_floor_silver(env: &mut Environment, save: id, key: id, floor: &FloorSilver) {
    let values: id = msg_class![env; NSMutableArray array];
    for &amount in &floor.0 {
        let value: id = msg_class![env; NSNumber numberWithInt:amount];
        () = msg![env; values addObject:value];
    }
    () = msg![env; save setPropertyValue:values forKey:key];
}

fn room_treasure(env: &mut Environment, arguments: id) -> RoomTreasure {
    let silver_type = get_static_str(env, "DestroyOnPickup.Silver");
    let monsters = field(env, arguments, "monsters");
    let count: u32 = msg![env; monsters count];
    let items = field(env, arguments, "items");
    let mut room = RoomTreasure { arguments, guarded: count != 0, other_items: Vec::new(), silver: 0, had_silver: false };
    for item in objects(env, items) {
        let kind = field(env, item, "type");
        let silver: bool = msg![env; kind isEqualToString:silver_type];
        if silver {
            let args = field(env, item, "arguments");
            let value = field(env, args, "amount");
            let amount: i32 = msg![env; value intValue];
            room.silver = room.silver.saturating_add(amount.max(0));
            room.had_silver = true;
        } else {
            room.other_items.push(item);
        }
    }
    room
}

fn silver_item(env: &mut Environment, floor: &str, index: usize, amount: i32) -> id {
    let original: id = msg_class![env; Silver pileOfSilverCreationDictionaryForAmount:amount];
    let item: id = msg_class![env; NSMutableDictionary dictionaryWithDictionary:original];
    let original_args = field(env, original, "arguments");
    let args: id = msg_class![env; NSMutableDictionary dictionaryWithDictionary:original_args];
    let name = from_rust_string(env, format!("{floor}#{index}"));
    put(env, args, "instanceName", name);
    release(env, name);
    put(env, item, "arguments", args);
    item
}

fn assign_silver(floor: &FloorSilver, rooms: &[RoomTreasure], first_visit: bool) -> Vec<Vec<(usize, i32)>> {
    let mut assigned = vec![Vec::new(); rooms.len()];
    let native = rooms.iter().enumerate().filter_map(|(index, room)| (room.silver > 0).then_some(index));
    if first_visit {
        for (chest, room) in floor.pending().zip(native) {
            assigned[room].push(chest);
        }
    } else {
        let order: Vec<_> = native.chain(rooms.iter().enumerate().filter_map(|(index, room)| {
            (room.silver == 0).then_some(index)
        })).collect();
        // In a smaller regenerated layout, one chest can hold several of the
        // remaining piles. If no room qualifies, every pile stays available.
        for (chest, &room) in floor.pending().zip(order.iter().cycle()) {
            assigned[room].push(chest);
        }
    }
    assigned
}

fn restore_floor_silver(env: &mut Environment, save: id, floor_name: &str, rooms: Vec<RoomTreasure>) -> bool {
    let key = from_rust_string(env, floor_name.to_owned());
    let stored = floor_silver(env, save, key);
    let first_visit = stored.is_none();
    let floor = stored.unwrap_or_else(|| FloorSilver::from_rooms(&rooms));
    if first_visit {
        set_floor_silver(env, save, key, &floor);
    }
    release(env, key);
    let assigned = assign_silver(&floor, &rooms, first_visit);
    for (room, chests) in rooms.into_iter().zip(assigned) {
        if !room.had_silver && chests.is_empty() {
            continue;
        }
        let items: id = msg_class![env; NSMutableArray array];
        for item in room.other_items {
            () = msg![env; items addObject:item];
        }
        for (index, amount) in chests {
            let item = silver_item(env, floor_name, index, amount);
            () = msg![env; items addObject:item];
        }
        put(env, room.arguments, "items", items);
    }
    if env.options.capture_frames {
        log!("Hunter Roguelike dungeon silver: {floor_name}, first {first_visit}, pending {}", floor.pending().count());
    }
    first_visit
}

fn restore_chests(env: &mut Environment, dungeon: id, room_arguments: Vec<id>) {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let name: id = msg![env; dungeon instanceName];
    let level: i32 = msg![env; dungeon level];
    if save == nil || name == nil || level <= 0 {
        return;
    }
    let name = to_rust_string(env, name).into_owned();
    let (guarded, unguarded): (Vec<_>, Vec<_>) = room_arguments.into_iter()
        .map(|args| room_treasure(env, args)).partition(|room| room.guarded);
    // Keep old unguarded balances and claim IDs. Older saves initialize the
    // guarded ledger when they next generate the floor.
    let first_unguarded = restore_floor_silver(env, save, &format!("{FLOOR_PREFIX}{name}:{level}"), unguarded);
    let first_guarded = restore_floor_silver(env, save, &format!("{FLOOR_PREFIX}Guarded.{name}:{level}"), guarded);
    if first_unguarded || first_guarded {
        () = msg![env; save safeSaveToFile];
    }
}

fn collect_chest_silver(env: &mut Environment, silver: id) -> bool {
    let name: id = msg![env; silver instanceName];
    if name == nil {
        return false;
    }
    let name = to_rust_string(env, name).into_owned();
    if !name.starts_with(FLOOR_PREFIX) {
        return false;
    }
    if let Some((floor_name, index)) = name.rsplit_once('#') {
        if let Ok(index) = index.parse::<usize>() {
            let save: id = msg_class![env; UserSavedData sharedInstance];
            if save != nil {
                let key = from_rust_string(env, floor_name.to_owned());
                if let Some(mut floor) = floor_silver(env, save, key) {
                    if let Some(amount) = floor.claim(index) {
                        // Silver's native pickup calls addSilver:. Commit the
                        // balance and chest status together through the native writer.
                        () = msg![env; save addSilver:amount];
                        set_floor_silver(env, save, key, &floor);
                        () = msg![env; save safeSaveToFile];
                        if env.options.capture_frames {
                            log!("Hunter Roguelike dungeon silver collected: {name}, {amount}");
                        }
                    }
                }
                release(env, key);
            }
        }
    }
    true
}

pub(super) fn before_guest_call(env: &mut Environment, receiver: id, imp: GuestFunction) -> bool {
    match imp.addr_with_thumb_bit() {
        CUSTOMIZE_ROOMS => {
            let outer = env.objc.hunter_roguelike.dungeon_treasure_rooms.replace(Vec::new());
            imp.call_without_pushing_stack_frame(env);
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            let rooms = std::mem::replace(&mut env.objc.hunter_roguelike.dungeon_treasure_rooms, outer).unwrap();
            restore_chests(env, receiver, rooms);
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            true
        }
        PICK_UP_SILVER => {
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            let handled = collect_chest_silver(env, receiver);
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            if handled {
                env.cpu.regs_mut()[0] = 1;
            }
            handled
        }
        _ => false,
    }
}

pub(super) fn after_guest_call(env: &mut Environment, imp: GuestFunction) {
    if imp.addr_with_thumb_bit() != BUILD_ROOM_TREASURE
        || env.cpu.regs()[Cpu::LR] != BUILD_ROOM_TREASURE_RETURN
        || env.objc.hunter_roguelike.dungeon_treasure_rooms.is_none()
    {
        return;
    }
    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    // customizeRooms: keeps the current RoomCreationData in r4. This call
    // supplies chest contents only when encounter-generated items are absent.
    let room = id::from_bits(regs[4]);
    let arguments: id = msg![env; room arguments];
    if arguments != nil {
        env.objc.hunter_roguelike.dungeon_treasure_rooms.as_mut().unwrap().push(arguments);
    }
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rooms(amounts: &[i32]) -> Vec<RoomTreasure> {
        amounts.iter().map(|&silver| RoomTreasure {
            arguments: nil, guarded: false, other_items: Vec::new(), silver, had_silver: silver > 0,
        }).collect()
    }

    #[test]
    fn first_visit_preserves_piles_and_first_room_positions() {
        let floor = FloorSilver(vec![120, 180, 250]);
        let assigned = assign_silver(&floor, &rooms(&[120, 0, 180, 250]), true);
        assert_eq!(assigned, vec![vec![(0, 120)], vec![], vec![(1, 180)], vec![(2, 250)]]);
    }

    #[test]
    fn only_unopened_piles_return_and_their_amounts_never_reroll() {
        let mut floor = FloorSilver(vec![120, 180, 250]);
        assert_eq!(floor.claim(0), Some(120));
        assert_eq!(floor.claim(1), Some(180));
        assert_eq!(floor.claim(1), None);
        assert_eq!(floor.claim(4), None);
        assert_eq!(assign_silver(&floor, &rooms(&[0, 999, 999]), false), vec![vec![], vec![(2, 250)], vec![]]);
        assert_eq!(floor.claim(2), Some(250));
        assert_eq!(floor.0, vec![-120, -180, -250]);
        assert_eq!(assign_silver(&floor, &rooms(&[999]), false), vec![vec![]]);
        assert_eq!(assign_silver(&FloorSilver(vec![]), &rooms(&[999]), false), vec![vec![]]);
    }

    #[test]
    fn fewer_rooms_can_offer_multiple_original_piles() {
        let floor = FloorSilver(vec![120, -180, 250]);
        assert_eq!(assign_silver(&floor, &rooms(&[]), false), Vec::<Vec<(usize, i32)>>::new());
        assert_eq!(assign_silver(&floor, &rooms(&[0]), false), vec![vec![(0, 120), (2, 250)]]);
    }

    #[test]
    fn guarded_chests_keep_their_amount_and_cannot_reopen_after_claim() {
        let guarded_rooms = rooms(&[180, 0, 250]);
        let mut guarded = FloorSilver::from_rooms(&guarded_rooms);
        assert_eq!(assign_silver(&guarded, &guarded_rooms, true),
            vec![vec![(0, 180)], vec![], vec![(1, 250)]]);
        assert_eq!(guarded.claim(0), Some(180));
        assert_eq!(guarded.claim(0), None);
        assert_eq!(assign_silver(&guarded, &rooms(&[]), false), Vec::<Vec<(usize, i32)>>::new());
        assert_eq!(assign_silver(&guarded, &rooms(&[999]), false), vec![vec![(1, 250)]]);
        let legacy_unguarded = FloorSilver(vec![-120, 200]);
        assert_eq!(assign_silver(&legacy_unguarded, &rooms(&[999]), false), vec![vec![(1, 200)]]);
    }
}
