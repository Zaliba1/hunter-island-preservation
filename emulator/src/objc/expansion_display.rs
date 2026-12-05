/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Battle result presentation for Zalibas Expansion.

use super::{id, msg, msg_class, nil, release, retain};
use crate::cpu::Cpu;
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::mem::MutPtr;
use crate::Environment;
use std::collections::HashMap;

const LIFE_INVERT: u32 = 0x17bc5d;
const RENDER_RESULT: u32 = 0xe3211;
const RESULT_DEALLOC: u32 = 0x9eb65;
const ADD_RESULT_PARAMETER: u32 = 0x9ec01;
const FAILED_STUN_MESSAGE_RETURN: u32 = 0xa46ed;

pub(super) fn observes_failed_stun(address: u32, return_address: u32) -> bool {
    address == ADD_RESULT_PARAMETER && return_address == FAILED_STUN_MESSAGE_RETURN
}

pub(super) fn failed_stun_message(env: &mut Environment) -> id {
    get_static_str(env, "ExpansionStunFailedKey")
}

pub(super) struct LifeResult {
    result: id,
    living: id,
    previous_hp: i32,
}

#[derive(Default)]
pub(super) struct State {
    life_invert_deltas: HashMap<id, i32>,
}

pub(super) enum After {
    LifeInvert(Vec<LifeResult>),
    Render { result: id, parameters: id, event: Option<id> },
}

pub(super) fn observes(address: u32) -> bool {
    matches!(address, LIFE_INVERT | RENDER_RESULT | RESULT_DEALLOC)
}

pub(super) fn before(env: &mut Environment, address: u32, receiver: id) -> Option<After> {
    match address {
        LIFE_INVERT => Some(After::LifeInvert(before_life_invert(env))),
        RENDER_RESULT => before_render(env),
        RESULT_DEALLOC => {
            env.objc.expansion_display.life_invert_deltas.remove(&receiver);
            None
        }
        _ => None,
    }
}

pub(super) fn after(env: &mut Environment, action: After) {
    match action {
        After::LifeInvert(results) => after_life_invert(env, results),
        After::Render { result, parameters, event } => {
            () = msg![env; result setParameterDictionaries:parameters];
            release(env, parameters);
            if let Some(event) = event {
                () = msg![env; result setTargetEventData:event];
                release(env, event);
            }
        }
    }
}

fn before_life_invert(env: &mut Environment) -> Vec<LifeResult> {
    let regs = env.cpu.regs();
    let results = id::from_bits(regs[2]);
    // The first stack argument is the ability. The encounter follows it.
    let stack = MutPtr::<id>::from_bits(regs[Cpu::SP]);
    let encounter = env.mem.read(stack + 1);
    let count: u32 = msg![env; results count];
    (0..count)
        .filter_map(|index| {
            let result: id = msg![env; results objectAtIndex:index];
            let living_id: u32 = msg![env; result livingID];
            let living: id = msg![env; encounter livingForUniqueID:living_id];
            if living == nil {
                return None;
            }
            let previous_hp: i32 = msg![env; living hp];
            Some(LifeResult { result, living, previous_hp })
        })
        .collect()
}

fn after_life_invert(env: &mut Environment, results: Vec<LifeResult>) {
    for LifeResult { result, living, previous_hp } in results {
        let hp: i32 = msg![env; living hp];
        let delta = hp - previous_hp;
        env.objc.expansion_display.life_invert_deltas.insert(result, delta);
        #[cfg(feature = "diagnostic-live-cycles")]
        if env.options.capture_frames {
            log!("Expansion Life Flip display: previous_hp={previous_hp} current_hp={hp} delta={delta}");
        }
    }
}

fn before_render(env: &mut Environment) -> Option<After> {
    let result = id::from_bits(env.cpu.regs()[2]);
    let delta = env.objc.expansion_display.life_invert_deltas.remove(&result)?;
    let parameters: id = msg![env; result parameterDictionaries];
    let parameters = retain(env, parameters);
    if delta != 0 {
        let displayed: id = msg_class![env; NSMutableDictionary dictionary];
        let (key, parameter) = if delta < 0 {
            let amount = delta.unsigned_abs();
            let living_id: u32 = msg![env; result livingID];
            let damage: id = msg_class![env; Damage damageWithAmount:amount
                element:0i32 sourceID:living_id sourceStat:0i32];
            (get_static_str(env, "damage"), damage)
        } else {
            let healing: id = msg_class![env; NSNumber numberWithInt:delta];
            (get_static_str(env, "healing"), healing)
        };
        () = msg![env; displayed setObject:parameter forKey:key];
        let for_render: id = if parameters == nil {
            msg_class![env; NSMutableArray array]
        } else {
            msg_class![env; NSMutableArray arrayWithArray:parameters]
        };
        () = msg![env; for_render addObject:displayed];
        () = msg![env; result setParameterDictionaries:for_render];
    }
    let event = if delta <= 0 {
        let original: id = msg![env; result targetEventData];
        let original = retain(env, original);
        if original != nil {
            // Preserve the original event timing and all unrelated render properties.
            let displayed: id = msg_class![env; NSMutableDictionary dictionaryWithDictionary:original];
            let builders = get_static_str(env, "effectBuilders");
            () = msg![env; displayed removeObjectForKey:builders];
            () = msg![env; result setTargetEventData:displayed];
        }
        Some(original)
    } else {
        None
    };
    Some(After::Render { result, parameters, event })
}
